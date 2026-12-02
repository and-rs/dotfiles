#pragma once

#include "process.h"

#include <filesystem>
#include <optional>
#include <string_view>

namespace captureTarget {
inline constexpr char selection[] = "selection";
inline constexpr char window[] = "window";
inline constexpr char screen[] = "screen";
bool valid(std::string_view target);
}  // namespace captureTarget

namespace recordingAudio {
inline constexpr char none[] = "none";
inline constexpr char desktop[] = "desktop";
inline constexpr char mic[] = "mic";
inline constexpr char both[] = "both";
// An empty source disables audio; no result means the ID is invalid.
std::optional<std::string_view> source(std::string_view audio);
}  // namespace recordingAudio

enum class RecordingStatus { Idle, Starting, Active, Saving, Unavailable };

struct Region {
	int x, y, width, height;
	std::string forGrim() const;
	std::string forRecorder() const;
};

int screenshot(const Arguments& args);
int recording(const Arguments& args);
RecordingStatus recordingStatus();
int launchCapture(const std::filesystem::path& executable, Arguments args);

void notify(std::string_view title, std::string_view detail = {}, bool failure = false);
std::filesystem::path captureDirectory();
bool privateDirectory(const std::filesystem::path& path);
void ensureCaptureDirectory(const std::filesystem::path& path);
void waitForRofi();
std::optional<Region> selectRegion();
std::string trim(std::string text);
std::string captureTimestamp();
