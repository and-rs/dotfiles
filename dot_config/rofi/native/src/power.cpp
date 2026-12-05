#include "menu.h"

#include <algorithm>
#include <array>
#include <stdexcept>
#include <system_error>

namespace {
struct Choice {
	std::string_view id;
	std::string_view label;
	unsigned icon;
	bool confirm;
};

constexpr std::array choices{
    Choice{"shutdown", "Shut down", 0xE3DA, true},
    Choice{"reboot", "Reboot", 0xE036, true},
    Choice{"suspend", "Suspend", 0xE53E, false},
    Choice{"hibernate", "Hibernate", 0xE0CC, false},
    Choice{"logout", "Log out", 0xE5DE, true},
};

int powerMenu(std::string_view message = {}) {
	menu("Power");
	metadata("message", message.empty() ? "" : labelMarkup(message));
	for (const auto& choice : choices) {
		row(choice.label, "power:" + std::string(choice.id), choice.icon);
	}
	return 0;
}
}  // namespace

int power() {
	const auto state = env("ROFI_RETV");
	if (state.empty() || state == "0") {
		return powerMenu();
	}
	if (state != "1") {
		return 0;
	}
	const auto selection = env("ROFI_INFO");
	if (selection == "confirm:cancel") {
		return 0;
	}
	std::string_view id = selection;
	const bool confirmed = id.starts_with("confirm:");
	if (!confirmed && !id.starts_with("power:")) {
		throw std::invalid_argument("Invalid power selection: " + selection);
	}
	id.remove_prefix(id.find(':') + 1);
	const auto choice = std::ranges::find(choices, id, &Choice::id);
	if (choice == choices.end() || (confirmed && !choice->confirm)) {
		throw std::invalid_argument("Invalid power selection: " + selection);
	}
	if (choice->confirm && !confirmed) {
		menu("Are you sure");
		metadata("message", "");
		row("Yes, " + std::string(choice->label), "confirm:" + std::string(id), choice->icon);
		row("No, cancel", "confirm:cancel", 0xE138);
		return 0;
	}
	Arguments command;
	if (id == "logout") {
		const auto session = env("XDG_SESSION_ID");
		if (session.empty()) {
			return powerMenu("Log out failed: XDG_SESSION_ID is missing.");
		}
		command = {"loginctl", "terminate-session", "--", session};
	} else {
		command = {"systemctl", "--check-inhibitors=yes",
		           id == "shutdown" ? "poweroff" : std::string(id)};
	}

	const auto failure = std::string(choice->label) + " failed: ";
	try {
		const auto result = commandOutput(std::move(command));
		if (result.status == 0) {
			return 0;
		}
		const auto detail = result.error.substr(0, result.error.find_first_of("\r\n"));
		if (!detail.empty()) {
			return powerMenu(failure + detail);
		}
		return powerMenu(failure + "command exited with status " + std::to_string(result.status));
	} catch (const std::system_error& error) {
		return powerMenu(failure + error.what());
	}
}
