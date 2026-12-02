#include "process.h"

#include <fcntl.h>
#include <spawn.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
#include <cerrno>
#include <csignal>
#include <cstdlib>
#include <iostream>
#include <system_error>
#include <thread>

extern char** environ;

namespace {
std::vector<char*> argv(Arguments& args) {
	std::vector<char*> pointers;
	for (auto& arg : args) {
		pointers.push_back(arg.data());
	}
	pointers.push_back(nullptr);
	return pointers;
}

std::string readCommandFile(int fd) {
	std::string text;
	char buffer[4096];
	while (text.size() < 64 * 1024) {
		const auto count = pread(fd, buffer, sizeof(buffer), text.size());
		if (count > 0) {
			text.append(buffer, count);
		} else if (count == 0) {
			break;
		} else if (errno != EINTR) {
			throw std::system_error(errno, std::generic_category(), "read command output");
		}
	}
	return text;
}
}  // namespace

FileDescriptor::~FileDescriptor() {
	if (fd_ >= 0) {
		close(fd_);
	}
}

std::string env(const char* name) {
	if (const char* value = std::getenv(name)) {
		return value;
	}
	return {};
}

pid_t spawn(Arguments args, Streams streams, bool detached) {
	auto pointers = argv(args);
	posix_spawn_file_actions_t actions;
	int error = posix_spawn_file_actions_init(&actions);
	if (error) {
		throw std::system_error(error, std::generic_category(), args.front());
	}
	const int redirects[]{streams.input, streams.output, streams.error};
	for (int fd = 0; fd < 3 && !error; ++fd) {
		if (redirects[fd] == devNull) {
			const int flags = fd == STDIN_FILENO ? O_RDONLY : O_WRONLY;
			error = posix_spawn_file_actions_addopen(&actions, fd, "/dev/null", flags, 0);
		} else if (redirects[fd] >= 0) {
			error = posix_spawn_file_actions_adddup2(&actions, redirects[fd], fd);
		}
	}
	pid_t pid;
	if (!error && detached) {
		posix_spawnattr_t attributes;
		error = posix_spawnattr_init(&attributes);
		if (!error) {
			error = posix_spawnattr_setflags(&attributes, POSIX_SPAWN_SETSID);
			if (!error) {
				error = posix_spawnp(&pid, pointers[0], &actions, &attributes, pointers.data(),
				                     environ);
			}
			posix_spawnattr_destroy(&attributes);
		}
	} else if (!error) {
		error = posix_spawnp(&pid, pointers[0], &actions, nullptr, pointers.data(), environ);
	}
	posix_spawn_file_actions_destroy(&actions);
	if (error) {
		throw std::system_error(error, std::generic_category(), args.front());
	}
	return pid;
}

int waitForProcess(pid_t pid, Milliseconds timeout) {
	using Clock = std::chrono::steady_clock;
	const auto deadline = Clock::now() + timeout;
	const bool bounded = timeout != Milliseconds::zero();
	int status = 0;
	for (;;) {
		const auto result = waitpid(pid, &status, bounded ? WNOHANG : 0);
		if (result == pid) {
			return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
		}
		if (result < 0 && errno != EINTR) {
			throw std::system_error(errno, std::generic_category(), "waitpid");
		}
		if (bounded && Clock::now() >= deadline) {
			// Only bounded query clients use this path; the recorder is never killed by a timeout.
			kill(pid, SIGKILL);
			while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
			}
			return 124;
		}
		if (result == 0) {
			std::this_thread::sleep_for(Milliseconds(5));
		}
	}
}

int runAction(Arguments args) {
	try {
		return waitForProcess(spawn(std::move(args), {.output = devNull}));
	} catch (const std::system_error& error) {
		std::cerr << error.what() << '\n';
		return 127;
	}
}

CommandResult commandOutput(Arguments args, Milliseconds timeout) {
	// An anonymous file avoids waiting for EOF on inherited pipes and works with stderr left
	// visible.
	const FileDescriptor output(memfd_create("rofi_command", MFD_CLOEXEC));
	const FileDescriptor error(memfd_create("rofi_command_error", MFD_CLOEXEC));
	if (output.get() < 0 || error.get() < 0) {
		throw std::system_error(errno, std::generic_category(), "memfd_create");
	}
	const auto status = waitForProcess(
	    spawn(std::move(args), {.output = output.get(), .error = error.get()}), timeout);
	return {status, readCommandFile(output.get()), readCommandFile(error.get())};
}

void exec(Arguments args) {
	auto pointers = argv(args);
	execvp(pointers[0], pointers.data());
	throw std::system_error(errno, std::generic_category(), args.front());
}
