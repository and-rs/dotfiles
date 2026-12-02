#include "capture.h"
#include "menu.h"
#include "niri.h"

#include <algorithm>
#include <charconv>
#include <ranges>

namespace {
constexpr unsigned screen = 0xE560;
constexpr unsigned window = 0xE5DA;
constexpr unsigned recordingIcon = 0xE3EE;
constexpr unsigned screenshotIcon = 0xE10E;
constexpr unsigned selectionIcon = 0xE1D6;
constexpr unsigned back = 0xE138;

const Workspace* focusedWorkspace(const NiriState& state) {
	if (state.workspaces) {
		const auto found = std::ranges::find_if(*state.workspaces, &Workspace::focused);
		if (found != state.workspaces->end()) {
			return &*found;
		}
	}
	return nullptr;
}

void recordingRow(RecordingStatus status) {
	switch (status) {
		case RecordingStatus::Idle:
			row("Screen recording", "recordings", recordingIcon);
			break;
		case RecordingStatus::Starting:
			row("Screen recording is starting", "unavailable", recordingIcon, true);
			row("Cancel recording setup", "stop-recording", recordingIcon);
			break;
		case RecordingStatus::Active:
			row("Stop recording", "stop-recording", recordingIcon);
			break;
		case RecordingStatus::Saving:
			row("Screen recording is saving", "unavailable", recordingIcon, true);
			break;
		case RecordingStatus::Unavailable:
			row("Recording status is unavailable", "unavailable", recordingIcon, true);
			break;
	}
}

void context(const Workspace& focused) {
	std::string label = "Position " + std::to_string(focused.index);
	if (!focused.output.empty()) {
		label += " · " + focused.output;
	}
	if (!focused.name.empty()) {
		label = "Workspace " + focused.name + " · " + label;
	}
	metadata("message", labelMarkup(label));
}

void root() {
	const auto state = readNiriState(true);
	const auto* focused = focusedWorkspace(state);
	menu("Desktop");
	if (!focused) {
		metadata("message", "");
		row(state.workspaces ? "No active workspace" : "Niri desktop context is unavailable",
		    "unavailable", screen, true);
	} else {
		context(*focused);
		const Window* activeWindow = nullptr;
		if (focused->activeWindow && state.windows) {
			const auto found =
			    std::ranges::find(*state.windows, *focused->activeWindow, &Window::id);
			if (found != state.windows->end()) {
				activeWindow = &*found;
			}
		}
		if (activeWindow) {
			const auto id = std::to_string(activeWindow->id);
			if (activeWindow->floating) {
				row("Tile window", "tile|" + id, window);
			} else {
				row("Float window", "float|" + id, window);
			}
			row("Toggle fullscreen", "fullscreen|" + id, window);
		} else {
			row("No window to float or tile", "unavailable", window, true);
		}
		if (!state.outputs || focused->output.empty()) {
			row("Monitor information is unavailable", "monitors", screen, true);
		} else if (std::ranges::any_of(*state.outputs, [&](const Output& output) {
			           return output.name != focused->output;
		           })) {
			row("Move workspace to monitor", "monitors", screen);
		} else {
			row("Move workspace to monitor (no other monitors)", "monitors", screen, true);
		}
		if (focused->index > 1) {
			row("Move workspace up", "up", window);
		} else {
			row("Move workspace up (already first)", "up", window, true);
		}
		const bool canMoveDown =
		    !focused->output.empty() &&
		    std::ranges::any_of(*state.workspaces, [&](const Workspace& entry) {
			    return entry.output == focused->output && entry.index > focused->index;
		    });
		if (canMoveDown) {
			row("Move workspace down", "down", window);
		} else {
			row("Move workspace down (already last)", "down", window, true);
		}
	}
	row("Screenshot", "screenshots", screenshotIcon);
	recordingRow(recordingStatus());
}

void monitors(const NiriState& state, std::string_view message = {}) {
	menu("Move workspace to monitor");
	const auto* focused = focusedWorkspace(state);
	if (focused) {
		context(*focused);
	}
	if (!focused) {
		metadata("message", "No active workspace is available to move.");
	} else if (!state.outputs) {
		metadata("message", "Monitor information is unavailable.");
	} else if (!message.empty()) {
		metadata("message", message);
	} else if (state.outputs->empty()) {
		metadata("message", "No other active monitors connected.");
	}
	if (focused && state.outputs) {
		for (const auto& output : *state.outputs) {
			row(output.name + ": " + output.make + " " + output.model, "monitor|" + output.name,
			    screen);
		}
	}
	row("Back", "root", back);
}

void action(Arguments args) {
	args.insert(args.begin(), {"niri", "msg", "action"});
	if (runAction(std::move(args)) != 0) {
		root();
		metadata("message", "Niri could not perform the action.");
	}
}

void captureMenu(bool screenshots) {
	const std::string prefix = screenshots ? "screenshot|" : "record|";
	menu(screenshots ? "Screenshot" : "Screen recording");
	metadata("message", "");
	const auto status = screenshots ? RecordingStatus::Idle : recordingStatus();
	if (status != RecordingStatus::Idle) {
		recordingRow(status);
	} else {
		row("Selection", prefix + "selection", selectionIcon);
		row(screenshots ? "Focused window" : "Window (pick in portal)", prefix + "window", window);
		row("Focused screen", prefix + "screen", screen);
	}
	row("Back", "root", back);
}

void audioMenu(const std::string& target) {
	menu("Recording audio");
	metadata("message", "");
	const std::string prefix = "start|" + target + '|';
	row("No audio", prefix + "none", 0xE456);
	row("Desktop audio", prefix + "desktop", screen);
	row("Microphone", prefix + "mic", 0xE326);
	row("Desktop + microphone", prefix + "both", 0xE450);
	row("Back", "recordings", back);
}

bool captureTarget(std::string_view target) {
	return target == "selection" || target == "window" || target == "screen";
}
}  // namespace

int desktop(const std::filesystem::path& executable) {
	const auto state = env("ROFI_RETV");
	if (state.empty() || state == "0") {
		root();
		return 0;
	}
	if (state != "1") {
		return 0;
	}
	const auto selected = env("ROFI_INFO");
	const auto separator = selected.find('|');
	const auto command = selected.substr(0, separator);
	const auto value =
	    separator == std::string::npos ? std::string{} : selected.substr(separator + 1);
	if (command == "screenshots" || command == "recordings") {
		captureMenu(command == "screenshots");
	} else if (command == "screenshot" && captureTarget(value)) {
		return launchCapture(executable, {"screenshot", value});
	} else if (command == "record" && captureTarget(value)) {
		audioMenu(value);
	} else if (command == "stop-recording") {
		return launchCapture(executable, {"record", "stop"});
	} else if (command == "start") {
		const auto split = value.find('|');
		if (split != std::string::npos) {
			const auto target = value.substr(0, split);
			const auto audio = value.substr(split + 1);
			if (captureTarget(target) &&
			    (audio == "none" || audio == "desktop" || audio == "mic" || audio == "both")) {
				return launchCapture(executable, {"record", "start", target, audio});
			}
		}
		root();
	} else if (command == "float" || command == "tile" || command == "fullscreen") {
		std::uint64_t id;
		const auto end = value.data() + value.size();
		const auto parsed = std::from_chars(value.data(), end, id);
		if (parsed.ec != std::errc{} || parsed.ptr != end) {
			root();
			return 0;
		}
		if (command == "float") {
			action({"move-window-to-floating", "--id", value});
		} else if (command == "tile") {
			action({"move-window-to-tiling", "--id", value});
		} else {
			action({"fullscreen-window", "--id", value});
		}
	} else if (command == "up" || command == "down") {
		action({"move-workspace-" + command});
	} else if (command == "monitors" || command == "monitor") {
		const auto state = readNiriState(false);
		if (command == "monitors") {
			monitors(state);
		} else if (focusedWorkspace(state) && state.outputs &&
		           std::ranges::find(*state.outputs, value, &Output::name) !=
		               state.outputs->end()) {
			action({"move-workspace-to-monitor", "--", value});
		} else {
			monitors(state, "That monitor disconnected. Choose another destination.");
		}
	} else {
		root();
	}
	return 0;
}
