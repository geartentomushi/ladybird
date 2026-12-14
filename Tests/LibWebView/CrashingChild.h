/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Optional.h>
#include <AK/StdLibExtras.h>
#include <LibCore/CrashHandler.h>
#include <LibCore/DirIterator.h>
#include <LibCore/File.h>
#include <LibFileSystem/FileSystem.h>
#include <LibTest/TemporaryDirectory.h>
#include <LibTest/TestCase.h>
#include <LibWebView/CrashReport.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

// Runs `crash` in a child process whose crash handler writes to `report`, and returns how the child ended. The child
// dumps no core, and exits with 0 if `crash` returns.
template<typename Crash>
int crash_child_running(WebView::CrashReport& report, Crash crash)
{
    rlim_t core_size_limit = 0;
#if defined(AK_OS_LINUX)
    struct rlimit inherited_limit;
    VERIFY(getrlimit(RLIMIT_CORE, &inherited_limit) == 0);
    // Linux skips piped core dumps for a limit of exactly one byte, not zero.
    core_size_limit = min<rlim_t>(1, inherited_limit.rlim_max);
#endif
    auto pid = fork();
    VERIFY(pid >= 0);
    if (pid == 0) {
        struct rlimit limit { core_size_limit, core_size_limit };
        VERIFY(setrlimit(RLIMIT_CORE, &limit) == 0);
        MUST(Core::CrashHandler::initialize(report.fd()));
        crash();
        _exit(0);
    }
    int status;
    VERIFY(waitpid(pid, &status, 0) == pid);
#if defined(AK_OS_LINUX)
    if (core_size_limit == 1 && WIFSIGNALED(status))
        EXPECT(!WCOREDUMP(status));
#endif
    return status;
}

// The text of the report that `report` saves for a process that ended with `status`, or nothing if it saves none, in
// which case it makes no directory for reports either.
inline Optional<ByteString> saved_report_text(WebView::CrashReport& report, int status)
{
    Test::TemporaryDirectory temporary_directory { "crash-report"sv };
    auto directory = temporary_directory.path().append("reports"sv).string();
    MUST(report.save(status, directory));
    if (!FileSystem::exists(directory))
        return {};

    Core::DirIterator iterator(directory, Core::DirIterator::SkipDots);
    VERIFY(iterator.has_next());
    auto file = MUST(Core::File::open(iterator.next_full_path(), Core::File::OpenMode::Read));
    VERIFY(!iterator.has_next());
    auto contents = MUST(file->read_until_eof());
    return ByteString { StringView { contents } };
}
