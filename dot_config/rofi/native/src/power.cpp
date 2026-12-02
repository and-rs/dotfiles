#include "menu.h"

#include <algorithm>
#include <array>
#include <stdexcept>

namespace {
struct Choice {
	std::string_view id;
	std::string_view label;
	unsigned icon;
	bool confirm;
};

constexpr std::array choices{
    Choice{"shutdown", "Shut down", 0xE036, true},
    Choice{"reboot", "Reboot", 0xE036, true},
    Choice{"suspend", "Suspend", 0xE53E, false},
    Choice{"hibernate", "Hibernate", 0xE0CC, false},
    Choice{"logout", "Log out", 0xE5DE, true},
};
}  // namespace

int power() {
	const auto state = env("ROFI_RETV");
	if (state.empty() || state == "0") {
		menu("Power");
		for (const auto& choice : choices) {
			row(choice.label, "power:" + std::string(choice.id), choice.icon);
		}
		return 0;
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
		row("Yes, " + std::string(choice->label), "confirm:" + std::string(id), choice->icon);
		row("No, cancel", "confirm:cancel", 0xE138);
		return 0;
	}
	if (id == "logout") {
		Arguments command{"loginctl", "terminate-session"};
		if (const auto session = env("XDG_SESSION_ID"); !session.empty()) {
			command.push_back(session);
		}
		return runAction(std::move(command));
	}
	return runAction({"systemctl", id == "shutdown" ? "poweroff" : std::string(id)});
}
