#pragma once

#include "process.h"

#include <filesystem>
#include <optional>
#include <string_view>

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
