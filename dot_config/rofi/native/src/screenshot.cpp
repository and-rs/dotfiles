#include "capture.h"

#include <fcntl.h>
#include <poll.h>
#include <sys/inotify.h>
#include <sys/mman.h>
#include <unistd.h>
#include <array>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <stdexcept>
#include <system_error>

namespace {
namespace fs = std::filesystem;
using namespace std::chrono_literals;

struct Staging {
	fs::path directory;
	fs::path file;
	~Staging() {
		std::error_code error;
		fs::remove(file, error);
		fs::remove(directory, error);
	}
};

fs::path screenshotDirectory() {
	fs::path directory = env("ROFI_SCREENSHOT_DIR");
	if (directory.empty()) {
		directory = fs::path(env("HOME")) / "Pictures/Screenshots";
	}
	if (!directory.is_absolute()) {
		throw std::runtime_error("The screenshot destination must be an absolute path.");
	}
	fs::create_directories(directory);
	return directory;
}

bool waitForImage(int fd) {
	const auto deadline = std::chrono::steady_clock::now() + 5s;
	while (std::chrono::steady_clock::now() < deadline) {
		const auto remaining =
		    std::chrono::ceil<Milliseconds>(deadline - std::chrono::steady_clock::now());
		if (remaining.count() <= 0) {
			break;
		}
		pollfd item{fd, POLLIN, 0};
		const auto result = poll(&item, 1, remaining.count());
		if (result < 0 && errno == EINTR) {
			continue;
		}
		if (result <= 0 || !(item.revents & POLLIN)) {
			break;
		}
		alignas(inotify_event) char buffer[4096];
		const auto bytes = read(fd, buffer, sizeof(buffer));
		for (ssize_t offset = 0; offset < bytes;) {
			const auto* event = reinterpret_cast<const inotify_event*>(buffer + offset);
			if (event->len && std::string_view(event->name) == "capture.png" &&
			    (event->mask & (IN_CLOSE_WRITE | IN_MOVED_TO))) {
				return true;
			}
			offset += sizeof(inotify_event) + event->len;
		}
	}
	return false;
}

bool completePng(const fs::path& path) {
	constexpr std::array<unsigned char, 8> signature{0x89, 'P', 'N', 'G', 0x0d, 0x0a, 0x1a, 0x0a};
	constexpr std::array<unsigned char, 12> lastChunk{0,   0,   0,    0,    'I',  'E',
	                                                  'N', 'D', 0xae, 0x42, 0x60, 0x82};
	std::ifstream image(path, std::ios::binary);
	auto header = signature;
	auto end = lastChunk;
	image.read(reinterpret_cast<char*>(header.data()), header.size());
	image.seekg(-static_cast<int>(end.size()), std::ios::end);
	image.read(reinterpret_cast<char*>(end.data()), end.size());
	return image && header == signature && end == lastChunk;
}

fs::path captureFocusedImage(const std::string& target) {
	const auto destination = screenshotDirectory();
	auto temporary = (destination / ".rofi_capture_XXXXXX").string();
	if (!mkdtemp(temporary.data())) {
		throw std::system_error(errno, std::generic_category(),
		                        "create screenshot staging directory");
	}
	const Staging stage{temporary, fs::path(temporary) / "capture.png"};
	const FileDescriptor watcher(inotify_init1(IN_CLOEXEC | IN_NONBLOCK));
	if (watcher.get() < 0 || inotify_add_watch(watcher.get(), stage.directory.c_str(),
	                                           IN_CLOSE_WRITE | IN_MOVED_TO) < 0) {
		throw std::system_error(errno, std::generic_category(), "watch Niri screenshot");
	}
	const auto capture = commandOutput(
	    {"niri", "msg", "action", "screenshot-" + target, "--path", stage.file.string()}, 3s);
	if (capture.status != 0) {
		throw std::runtime_error("Niri could not capture the " + target + ": " +
		                         trim(capture.error));
	}
	if (!waitForImage(watcher.get()) || !completePng(stage.file)) {
		throw std::runtime_error("Niri did not write a complete screenshot.");
	}
	const auto filename = "screenshot-at-" + captureTimestamp() + '-' +
	                      temporary.substr(temporary.size() - 6) + ".png";
	const auto saved = destination / filename;
	if (renameat2(AT_FDCWD, stage.file.c_str(), AT_FDCWD, saved.c_str(), RENAME_NOREPLACE) != 0) {
		throw std::system_error(errno, std::generic_category(),
		                        "save screenshot to " + saved.string());
	}
	return saved;
}

void focusedScreenshot(const std::string& target) {
	const auto saved = captureFocusedImage(target);
	try {
		if (waitForProcess(spawn({"satty", "--filename", saved.string()}, {.output = devNull})) ==
		    0) {
			return;
		}
	} catch (const std::system_error& error) {
		throw std::runtime_error("Saved to " + saved.string() +
		                         "; could not open it in Satty: " + error.what());
	}
	throw std::runtime_error("Saved to " + saved.string() + "; Satty could not open it.");
}

void regionScreenshot() {
	const auto geometry = selectRegion();
	if (!geometry) {
		return;
	}
	const FileDescriptor image(memfd_create("rofi_screenshot", MFD_CLOEXEC));
	if (image.get() < 0) {
		throw std::system_error(errno, std::generic_category(), "create region screenshot buffer");
	}
	if (waitForProcess(
	        spawn({"grim", "-g", geometry->forGrim(), "-t", "ppm", "-"}, {.output = image.get()}),
	        5s) != 0 ||
	    lseek(image.get(), 0, SEEK_END) <= 0 || lseek(image.get(), 0, SEEK_SET) < 0) {
		throw std::runtime_error("grim did not capture the selected region.");
	}
	if (waitForProcess(
	        spawn({"satty", "--filename", "-"}, {.input = image.get(), .output = devNull})) != 0) {
		throw std::runtime_error("Satty could not open the region screenshot.");
	}
}
}  // namespace

int screenshot(const Arguments& args) {
	if (args.size() != 1 ||
	    (args[0] != "selection" && args[0] != "screen" && args[0] != "window")) {
		notify("Screenshot failed", "Expected selection, window, or screen.", true);
		return 2;
	}
	try {
		waitForRofi();
		if (args[0] == "selection") {
			regionScreenshot();
		} else {
			focusedScreenshot(args[0]);
		}
		return 0;
	} catch (const std::exception& error) {
		notify("Screenshot failed", error.what(), true);
		return 1;
	}
}
