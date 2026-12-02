#pragma once

#include <sys/types.h>
#include <chrono>
#include <string>
#include <vector>

using Arguments = std::vector<std::string>;
using Milliseconds = std::chrono::milliseconds;

class FileDescriptor {
   public:
	explicit FileDescriptor(int fd) : fd_(fd) {}
	~FileDescriptor();
	FileDescriptor(const FileDescriptor&) = delete;
	FileDescriptor& operator=(const FileDescriptor&) = delete;
	int get() const { return fd_; }

   private:
	int fd_;
};

struct Streams {
	int input = -1;
	int output = -1;
	int error = -1;
};

constexpr int devNull = -2;

struct CommandResult {
	int status;
	std::string output;
	std::string error;
};

std::string env(const char* name);
pid_t spawn(Arguments args, Streams streams = {}, bool detached = false);
int waitForProcess(pid_t pid, Milliseconds timeout = Milliseconds::zero());
int runAction(Arguments args);
CommandResult commandOutput(Arguments args, Milliseconds timeout = Milliseconds::zero());
void exec(Arguments args);
