#include "capture.h"
#include "niri.h"

#include <fcntl.h>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <nlohmann/json.hpp>
#include <sstream>
#include <stdexcept>
#include <system_error>
#include <thread>

namespace {
namespace fs = std::filesystem;
using namespace std::chrono_literals;
using Json = nlohmann::json;

struct Session {
	fs::path directory;
	fs::path output;

	fs::path socket() const { return directory / "gsr.sock"; }
	fs::path stopping() const { return directory / "stopping"; }
	fs::path firstFrame() const { return output.string() + ".ts"; }
};

bool tryLock(int fd) {
	if (fd < 0) {
		throw std::system_error(errno, std::generic_category(), "open recording lock");
	}
	if (flock(fd, LOCK_EX | LOCK_NB) == 0) {
		return true;
	}
	if (errno == EWOULDBLOCK) {
		return false;
	}
	throw std::system_error(errno, std::generic_category(), "lock recording state");
}

bool locked(const fs::path& lock) {
	const FileDescriptor fd(open(lock.c_str(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW));
	if (fd.get() < 0 && errno == ENOENT) {
		return false;
	}
	return !tryLock(fd.get());
}

std::optional<Session> readSession(const fs::path& root) {
	const auto state = root / "recording.json";
	std::ifstream input(state);
	if (!input && !fs::exists(state)) {
		return std::nullopt;
	}
	const auto json = Json::parse(input, nullptr, false);
	const auto token = json.find("session");
	const auto output = json.find("output");
	if (token == json.end() || output == json.end() || !token->is_string() ||
	    !output->is_string()) {
		throw std::runtime_error("Invalid recording state: " + state.string());
	}
	const auto key = token->get<std::string>();
	const fs::path file = output->get<std::string>();
	if (key.size() != 6 ||
	    key.find_first_not_of("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz") !=
	        std::string::npos ||
	    !file.is_absolute() || file.extension() != ".mp4") {
		throw std::runtime_error("Invalid recording paths in " + state.string());
	}
	return Session{root / ("session_" + key), file};
}

bool listening(const Session& session) {
	const FileDescriptor fd(socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0));
	sockaddr_un address{};
	const auto path = session.socket().string();
	if (fd.get() < 0 || path.size() >= sizeof(address.sun_path)) {
		return false;
	}
	address.sun_family = AF_UNIX;
	std::memcpy(address.sun_path, path.c_str(), path.size() + 1);
	return connect(fd.get(), reinterpret_cast<const sockaddr*>(&address), sizeof(address)) == 0;
}

bool firstFrameWritten(const Session& session) {
	std::ifstream input(session.firstFrame());
	std::string monotonicLabel, realtimeLabel;
	std::uint64_t monotonic, realtime;
	return (input >> monotonicLabel >> realtimeLabel >> monotonic >> realtime) &&
	       monotonicLabel == "monotonic_microsec" && realtimeLabel == "realtime_microsec";
}

void removeSession(const fs::path& root, const Session& session) {
	std::error_code error;
	if (privateDirectory(session.directory)) {
		fs::remove(session.socket(), error);
		fs::remove(session.stopping(), error);
		fs::remove(session.directory, error);
	}
	fs::remove(root / "recording.json");
}

Session newSession(const fs::path& root) {
	fs::path videos = env("XDG_VIDEOS_DIR");
	if (videos.empty()) {
		videos = fs::path(env("HOME")) / "Videos";
	}
	if (!videos.is_absolute()) {
		throw std::runtime_error("The Videos destination must be an absolute path.");
	}
	fs::create_directories(videos);
	const auto timestamp = captureTimestamp();
	auto directory = (root / "session_XXXXXX").string();
	if (!mkdtemp(directory.data())) {
		throw std::system_error(errno, std::generic_category(), "create recording session");
	}
	const auto key = directory.substr(directory.size() - 6);
	const Session session{directory,
	                      videos / ("screenrecording-" + timestamp + '-' + key + ".mp4")};
	try {
		if (session.socket().string().size() >= sizeof(sockaddr_un::sun_path)) {
			throw std::runtime_error(
			    "The recording runtime directory is too long for the recorder socket.");
		}
		if (fs::exists(session.output) || fs::exists(session.firstFrame())) {
			throw std::runtime_error("A capture with the same name already exists. Try again.");
		}
		const auto pending = session.directory / "recording.json";
		{
			std::ofstream output(pending);
			output.exceptions(std::ios::failbit | std::ios::badbit);
			output << Json{{"session", key}, {"output", session.output.string()}};
			output.close();
		}
		fs::rename(pending, root / "recording.json");
	} catch (...) {
		std::error_code error;
		fs::remove(session.directory / "recording.json", error);
		fs::remove(session.directory, error);
		throw;
	}
	return session;
}

std::string logTail(const fs::path& log) {
	std::ifstream input(log);
	if (!input) {
		return {};
	}
	input.seekg(0, std::ios::end);
	const auto size = input.tellg();
	if (size > std::streamoff(8192)) {
		input.seekg(-8192, std::ios::end);
	} else {
		input.seekg(0);
	}
	return trim(std::string(std::istreambuf_iterator<char>(input), {}));
}

std::optional<Arguments> recordingTarget(const std::string& target) {
	if (target == "selection") {
		const auto region = selectRegion();
		if (!region) {
			return std::nullopt;
		}
		return Arguments{"-w", "region", "-region", region->forRecorder()};
	}
	if (target == "window") {
		return Arguments{"-w", "portal"};
	}
	const auto output = focusedOutput();
	if (output.empty()) {
		throw std::runtime_error("Niri could not identify the focused screen.");
	}
	const auto monitors = commandOutput({"gpu-screen-recorder", "--list-monitors"}, 3s);
	std::istringstream lines(monitors.output);
	std::string line;
	while (monitors.status == 0 && std::getline(lines, line)) {
		if (trim(line.substr(0, line.find('|'))) == output) {
			return Arguments{"-w", output};
		}
	}
	throw std::runtime_error("GPU Screen Recorder cannot capture " + output + ".");
}

int watchRecorder(pid_t pid, const Session& session, const fs::path& log, bool portal) {
	if (portal) {
		notify("Choose a window to record", "Select a window in the screen-capture dialog.");
	}
	bool started = false;
	while (!started) {
		int status = 0;
		const auto result = waitpid(pid, &status, WNOHANG);
		if (result == pid) {
			break;
		}
		if (result < 0 && errno != EINTR) {
			throw std::system_error(errno, std::generic_category(), "wait for recorder");
		}
		if (firstFrameWritten(session)) {
			started = true;
			if (!fs::exists(session.stopping())) {
				notify("Screen recording started", session.output.string());
			}
		} else {
			std::this_thread::sleep_for(40ms);
		}
	}
	if (started) {
		waitForProcess(pid);
	}
	std::error_code error;
	fs::remove(session.firstFrame(), error);
	if (fs::exists(session.stopping())) {
		return 0;  // The process that requested Stop owns the final notification.
	}
	const auto details = logTail(log);
	if (portal && !started &&
	    details.find("desktop portal capture was canceled by the user") != std::string::npos) {
		return 0;
	}
	if (details.find("gsr-kms-server is missing sys_admin cap") != std::string::npos) {
		throw std::runtime_error("KMS permission is missing for gsr-kms-server. See " +
		                         log.string());
	}
	if (started) {
		throw std::runtime_error("The recorder exited without confirming a save. Check " +
		                         session.output.string() + " and " + log.string());
	}
	const auto previousLine = details.find_last_of('\n');
	const auto lastLine =
	    details.substr(previousLine == std::string::npos ? 0 : previousLine + 1, 200);
	throw std::runtime_error("The recorder exited before capturing a frame. " + lastLine +
	                         " Log: " + log.string());
}

int startRecording(const std::string& target, const std::string& audio) {
	const auto root = captureDirectory();
	ensureCaptureDirectory(root);
	const FileDescriptor owner(
	    open((root / "owner_lock").c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
	if (!tryLock(owner.get())) {
		throw std::runtime_error("A Rofi recording is already starting or in progress.");
	}
	{
		const FileDescriptor stop(
		    open((root / "stop_lock").c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
		if (!tryLock(stop.get())) {
			throw std::runtime_error("Wait for the current recording to finish saving.");
		}
		if (const auto previous = readSession(root)) {
			if (listening(*previous)) {
				throw std::runtime_error("A Rofi recording is already in progress.");
			}
			removeSession(root, *previous);
		}
	}
	waitForRofi();
	auto arguments = recordingTarget(target);
	if (!arguments) {
		return 0;
	}
	if (commandOutput({"gsr-cli", "--help"}, 2s).status != 0) {
		throw std::runtime_error("GPU Screen Recorder with gsr-cli support is required.");
	}
	const auto session = newSession(root);
	const auto log = root / "recording.log";
	const FileDescriptor logFile(
	    open(log.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0600));
	if (logFile.get() < 0) {
		throw std::system_error(errno, std::generic_category(), log.string());
	}
	auto& args = *arguments;
	args.insert(args.begin(), "gpu-screen-recorder");
	args.insert(args.end(), {"-f", "60", "-k", "h264", "-encoder", "gpu", "-fallback-cpu-encoding",
	                         "yes", "-ipc", session.socket().string(), "-write-first-frame-ts",
	                         "yes", "-o", session.output.string()});
	if (audio != "none") {
		std::string source = "default_output";
		if (audio == "mic") {
			source = "default_input";
		} else if (audio == "both") {
			source += "|default_input";
		}
		args.insert(args.end(), {"-a", std::move(source), "-ac", "aac"});
	}
	const auto pid =
	    spawn(std::move(args), {.input = devNull, .output = logFile.get(), .error = logFile.get()});
	return watchRecorder(pid, session, log, target == "window");
}

int stopRecording() {
	const auto root = captureDirectory();
	if (!privateDirectory(root)) {
		throw std::runtime_error("No Rofi recording is active.");
	}
	const FileDescriptor stop(
	    open((root / "stop_lock").c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
	if (!tryLock(stop.get())) {
		notify("Screen recording is still saving");
		return 0;
	}
	const auto session = readSession(root);
	if (!session || !listening(*session)) {
		if (locked(root / "owner_lock")) {
			notify("Screen recording is not ready to stop",
			       "Cancel the screen-capture dialog if it is open, or try again shortly.");
			return 1;
		}
		throw std::runtime_error("No Rofi recording is active.");
	}
	const FileDescriptor stopping(
	    open(session->stopping().c_str(), O_WRONLY | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
	if (stopping.get() < 0) {
		throw std::system_error(errno, std::generic_category(), "mark recording as saving");
	}
	const bool hadFrame = firstFrameWritten(*session);
	CommandResult result;
	try {
		result = commandOutput({"gsr-cli", "-ipc", session->socket().string(), "stop"}, 20s);
	} catch (...) {
		fs::remove(session->stopping());
		throw;
	}
	if (result.status == 124) {
		notify("Screen recording save is still unconfirmed",
		       "The recorder and output were left intact: " + session->output.string(), true);
		return 1;
	}
	if (result.status != 0) {
		if (listening(*session)) {
			fs::remove(session->stopping());
		}
		throw std::runtime_error("GPU Screen Recorder could not confirm the save: " +
		                         trim(result.error));
	}
	std::error_code error;
	fs::remove(session->firstFrame(), error);
	if (!hadFrame && trim(result.output).empty()) {
		notify("Recording setup canceled");
		return 0;
	}
	const auto fileStatus = fs::symlink_status(session->output, error);
	if (trim(result.output) != session->output.string() || error ||
	    !fs::is_regular_file(fileStatus) || fs::file_size(session->output, error) == 0 || error) {
		throw std::runtime_error("GPU Screen Recorder did not confirm the expected nonempty MP4: " +
		                         session->output.string());
	}
	notify("Screen recording saved", session->output.string());
	return 0;
}
}  // namespace

RecordingStatus recordingStatus() {
	try {
		const auto root = captureDirectory();
		if (!privateDirectory(root)) {
			return RecordingStatus::Idle;
		}
		const auto session = readSession(root);
		if (session && fs::exists(session->stopping()) && locked(root / "stop_lock")) {
			return RecordingStatus::Saving;
		}
		if (!locked(root / "owner_lock") && (!session || !listening(*session))) {
			return RecordingStatus::Idle;
		}
		if (session && fs::exists(session->stopping())) {
			return RecordingStatus::Saving;
		}
		if (session && firstFrameWritten(*session)) {
			return RecordingStatus::Active;
		}
		return RecordingStatus::Starting;
	} catch (const std::exception&) {
		return RecordingStatus::Unavailable;
	}
}

int recording(const Arguments& args) {
	try {
		if (args.size() == 1 && args[0] == "stop") {
			return stopRecording();
		}
		if (args.size() == 3 && args[0] == "start" &&
		    (args[1] == "selection" || args[1] == "screen" || args[1] == "window") &&
		    (args[2] == "none" || args[2] == "desktop" || args[2] == "mic" || args[2] == "both")) {
			return startRecording(args[1], args[2]);
		}
		notify("Screen recording failed", "Expected record start TARGET AUDIO or record stop.",
		       true);
		return 2;
	} catch (const std::exception& error) {
		notify("Screen recording failed", error.what(), true);
		return 1;
	}
}
