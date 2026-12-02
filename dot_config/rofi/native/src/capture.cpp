#include "capture.h"
#include "niri.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>
#include <charconv>
#include <ctime>
#include <iostream>
#include <stdexcept>
#include <thread>

namespace {
namespace fs = std::filesystem;
using namespace std::chrono_literals;
}  // namespace

bool captureTarget::valid(std::string_view target) {
	return target == selection || target == window || target == screen;
}

std::optional<std::string_view> recordingAudio::source(std::string_view audio) {
	if (audio == none) {
		return std::string_view{};
	}
	if (audio == desktop) {
		return "default_output";
	}
	if (audio == mic) {
		return "default_input";
	}
	if (audio == both) {
		return "default_output|default_input";
	}
	return std::nullopt;
}

int launchCapture(const std::filesystem::path& executable, Arguments args) {
	try {
		const auto directory = captureDirectory();
		ensureCaptureDirectory(directory);
		const auto log = directory / "actions.log";
		const FileDescriptor logFile(
		    open(log.c_str(), O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
		if (logFile.get() < 0) {
			throw std::system_error(errno, std::generic_category(), log.string());
		}
		args.insert(args.begin(), executable.string());
		// Rofi's script mode has to reach EOF before its layer is dismissed. No worker
		// may inherit the script-mode stdout or wait on Rofi's stdin.
		spawn(std::move(args), {.input = devNull, .output = devNull, .error = logFile.get()}, true);
		return 0;
	} catch (const std::exception& error) {
		notify("Could not start capture", error.what(), true);
		return 1;
	}
}

fs::path captureDirectory() {
	if (const fs::path directory = env("ROFI_CAPTURE_RUNTIME_DIR"); directory.is_absolute()) {
		return directory / "rofi_capture";
	}
	if (const fs::path directory = env("XDG_RUNTIME_DIR"); directory.is_absolute()) {
		return directory / "rofi_capture";
	}
	return fs::path("/tmp") / ("rofi_capture_" + std::to_string(geteuid()));
}

bool privateDirectory(const fs::path& path) {
	struct stat info{};
	if (lstat(path.c_str(), &info) != 0) {
		if (errno == ENOENT) {
			return false;
		}
		throw std::system_error(errno, std::generic_category(), path.string());
	}
	if (!S_ISDIR(info.st_mode) || info.st_uid != geteuid() || (info.st_mode & 0077) != 0) {
		throw std::runtime_error("Capture runtime directory is not private: " + path.string());
	}
	return true;
}

void ensureCaptureDirectory(const fs::path& path) {
	if (mkdir(path.c_str(), 0700) != 0 && errno != EEXIST) {
		throw std::system_error(errno, std::generic_category(), path.string());
	}
	if (!privateDirectory(path)) {
		throw std::runtime_error("Capture runtime directory disappeared: " + path.string());
	}
}

void notify(std::string_view title, std::string_view detail, bool failure) {
	try {
		Arguments args{"notify-send", "-a", "Rofi Capture"};
		if (failure) {
			args.insert(args.end(), {"-u", "critical"});
		}
		args.insert(args.end(), {"--", std::string(title), std::string(detail)});
		if (waitForProcess(
		        spawn(std::move(args), {.input = devNull, .output = devNull, .error = devNull}),
		        2s) == 0) {
			return;
		}
	} catch (const std::system_error&) {
		// Still report the action result when no notification service is available.
	}
	std::cerr << title;
	if (!detail.empty()) {
		std::cerr << ": " << detail;
	}
	std::cerr << '\n';
}

void waitForRofi() {
	const auto deadline = std::chrono::steady_clock::now() + 600ms;
	do {
		if (const auto visible = rofiLayerVisible(); visible && !*visible) {
			return;
		}
		std::this_thread::sleep_for(20ms);
	} while (std::chrono::steady_clock::now() < deadline);
	throw std::runtime_error(
	    "Niri could not confirm that Rofi closed. Try again after closing the menu.");
}

std::string trim(std::string text) {
	const auto first = text.find_first_not_of(" \t\r\n");
	if (first == std::string::npos) {
		return {};
	}
	return text.substr(first, text.find_last_not_of(" \t\r\n") - first + 1);
}

std::optional<Region> selectRegion() {
	const auto selected = commandOutput({"slurp"});
	const auto geometry = trim(selected.output);
	if (selected.status == 1 && geometry.empty() && trim(selected.error).empty()) {
		return std::nullopt;
	}
	if (selected.status != 0) {
		throw std::runtime_error("Region selection failed: " + trim(selected.error));
	}
	std::string_view remaining = geometry;
	const auto invalid = [] {
		throw std::runtime_error("slurp returned invalid region geometry.");
	};
	const auto readNumber = [&] {
		int number = 0;
		const auto parsed =
		    std::from_chars(remaining.data(), remaining.data() + remaining.size(), number);
		if (parsed.ec != std::errc{}) {
			invalid();
		}
		remaining.remove_prefix(parsed.ptr - remaining.data());
		return number;
	};
	const auto delimiter = [&](char value) {
		if (!remaining.starts_with(value)) {
			invalid();
		}
		remaining.remove_prefix(1);
	};
	Region result{};
	result.x = readNumber();
	delimiter(',');
	result.y = readNumber();
	if (remaining.empty() || (remaining.front() != ' ' && remaining.front() != '\t')) {
		invalid();
	}
	while (remaining.starts_with(' ') || remaining.starts_with('\t')) {
		remaining.remove_prefix(1);
	}
	result.width = readNumber();
	delimiter('x');
	result.height = readNumber();
	if (!remaining.empty() || result.width <= 0 || result.height <= 0) {
		invalid();
	}
	return result;
}

std::string Region::forGrim() const {
	return std::to_string(x) + ',' + std::to_string(y) + ' ' + std::to_string(width) + 'x' +
	       std::to_string(height);
}

std::string Region::forRecorder() const {
	return std::to_string(width) + 'x' + std::to_string(height) + '+' + std::to_string(x) + '+' +
	       std::to_string(y);
}

std::string captureTimestamp() {
	const auto now = std::time(nullptr);
	std::tm local{};
	char buffer[32];
	if (!localtime_r(&now, &local) ||
	    !std::strftime(buffer, sizeof(buffer), "%Y-%m-%d-%H-%M-%S", &local)) {
		throw std::runtime_error("Could not format the capture time.");
	}
	return buffer;
}
