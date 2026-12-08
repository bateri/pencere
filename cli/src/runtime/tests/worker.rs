//! Workers: a module in an interpreter of its own, on a thread of its own. A call that computes does not
//! hold the app, what the module holds stays between calls, a call that is given up ends where it runs and
//! the next is answered, what crosses is copied whole, and `count` is how many calls run at once.

use super::{Exit, run_files};

fn outcome(exit: &Exit, printed: &str) {
    assert_eq!(*exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_call_that_filters_a_hundred_thousand_lines_does_not_hold_the_app_and_tells_how_far_it_is() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, time = pencere.worker, pencere.time
            local lines = {}
            for number = 1, 100000 do
                lines[number] = "line " .. number
            end
            local text = table.concat(lines, "\n")
            local w = worker.start("lines")
            local ticks, heard = 0, 0
            local timer = time.every(0.01, function()
                ticks = ticks + 1
            end)
            local result = w:call("filter", { text = text, seconds = 0.4 }, {
                progress = function(value)
                    heard = value.rounds
                end,
            })
            timer:stop()
            print(result.kept, result.rounds >= 1, ticks >= 10, heard >= 1)
            local ok, err = pcall(w.call, w, "filter", { text = text, seconds = 30 }, {
                progress = function()
                    return false
                end,
            })
            print(ok, err.code)
            w:stop()
            "#,
        ),
        (
            "lines.lua",
            r#"
            local pencere = require("pencere")
            local lines = {}
            function lines.filter(params, job)
                local started = pencere.time.monotonic()
                local kept, rounds = 0, 0
                repeat
                    kept = 0
                    for line in string.gmatch(params.text, "[^\n]+") do
                        if string.find(line, "7", 1, true) then
                            kept = kept + 1
                        end
                    end
                    rounds = rounds + 1
                    job:progress({ rounds = rounds })
                until pencere.time.monotonic() - started >= params.seconds
                return { kept = kept, rounds = rounds }
            end
            return lines
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(printed, "40951\ttrue\ttrue\ttrue\nfalse\tstopped\n");
}

#[test]
fn what_the_module_holds_stays_between_calls_and_a_failure_crosses_with_its_code_and_a_print_goes_to_the_app_log()
 {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("counter")
            print(w:call("bump", { by = 1 }), w:call("bump", { by = 2 }))
            w:call("say")
            local lib = w:call("library")
            print(lib.serve, lib.files, lib.host, lib.read, lib.signal, lib.fs, lib.twice)
            local function code(name, params)
                local ok, err = pcall(w.call, w, name, params)
                return ok, err.code, err.message
            end
            print(code("quota"))
            print((select(2, code("plain"))))
            print((select(2, code("missing"))))
            print((select(2, code("leaky"))))
            local ok, err = pcall(w.call, w, "bump", { by = function() end })
            print(ok, tostring(err):find("cannot cross", 1, true) ~= nil, tostring(err):find("by", 1, true) ~= nil)
            local cycle = {}
            cycle.again = cycle
            local ok3, err3 = pcall(w.call, w, "bump", cycle)
            print(ok3, tostring(err3):find("holds itself", 1, true) ~= nil)
            local ok1, err1 = pcall(worker.start, "nothing_of_the_kind")
            print(ok1, err1.code)
            local ok2, err2 = pcall(worker.start, "counter", { count = 0 })
            print(ok2, tostring(err2):find("count", 1, true) ~= nil)
            local waiting = task.spawn(function()
                return pcall(w.call, w, "wait")
            end)
            w:stop()
            local _, failure = waiting:wait()
            print(failure.code)
            print((select(2, pcall(w.call, w, "bump"))).code)
            "#,
        ),
        (
            "helper.lua",
            "return { twice = function(n) return n * 2 end }",
        ),
        (
            "counter.lua",
            r#"
            local pencere = require("pencere")
            local counter, n = {}, 0
            function counter.bump(params)
                n = n + params.by
                return n
            end
            function counter.say()
                print("said in the worker")
            end
            function counter.library()
                return {
                    serve = pencere.serve ~= nil,
                    files = pencere.files ~= nil,
                    host = pencere.host ~= nil,
                    read = pencere.io.read ~= nil or pencere.io.read_line ~= nil or pencere.io.read_stdin ~= nil,
                    signal = pencere.process.on_signal ~= nil,
                    fs = pencere.fs ~= nil,
                    twice = require("helper").twice(21),
                }
            end
            function counter.quota()
                error(pencere.failure("quota", "over the quota", { kind = "daily" }))
            end
            function counter.plain()
                error("a plain mistake")
            end
            function counter.leaky()
                return { f = function() end }
            end
            function counter.wait()
                pencere.time.sleep(60)
            end
            return counter
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "1\t3",
            "said in the worker",
            "false\tfalse\tfalse\tfalse\tfalse\ttrue\t42",
            "false\tquota\tover the quota",
            "internal",
            "not-found",
            "invalid",
            "false\ttrue\ttrue",
            "false\ttrue",
            "false\tnot-found",
            "false\ttrue",
            "closed",
            "closed",
        ],
        "{printed}"
    );
}

#[test]
fn a_call_that_is_given_up_ends_where_it_runs_and_the_next_call_is_answered() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("jobs")
            local function given_up(name)
                local ok, err = pcall(task.timeout, 0.3, w.call, w, name)
                local ok2, answer = pcall(task.timeout, 5, w.call, w, "echo", name)
                print(name, ok, err.code, ok2, answer)
            end
            given_up("spin")
            given_up("nap")
            given_up("polite")
            given_up("swallow")
            w:stop()
            "#,
        ),
        (
            "jobs.lua",
            r#"
            local pencere = require("pencere")
            local jobs = {}
            function jobs.spin()
                while true do
                end
            end
            function jobs.nap()
                pencere.time.sleep(60)
            end
            function jobs.polite(_, job)
                pcall(function()
                    while not job.cancelled do
                        local n = 0
                        for i = 1, 1000 do
                            n = n + i
                        end
                    end
                end)
                print("polite stopped", job.cancelled)
            end
            -- A function that catches what ends it and goes on computing is ended again.
            function jobs.swallow()
                while true do
                    pcall(function()
                        local n = 0
                        for i = 1, 100000 do
                            n = n + i
                        end
                    end)
                end
            end
            function jobs.echo(params)
                return params
            end
            return jobs
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    let lines: Vec<&str> = printed.lines().collect();
    assert!(
        lines.contains(&"spin\tfalse\ttimeout\ttrue\tspin"),
        "{printed}"
    );
    assert!(
        lines.contains(&"nap\tfalse\ttimeout\ttrue\tnap"),
        "{printed}"
    );
    assert!(
        lines.contains(&"polite\tfalse\ttimeout\ttrue\tpolite"),
        "{printed}"
    );
    assert!(
        lines.contains(&"swallow\tfalse\ttimeout\ttrue\tswallow"),
        "{printed}"
    );
    assert!(lines.contains(&"polite stopped\ttrue"), "{printed}");
}

#[test]
fn a_megabyte_of_what_is_not_utf8_and_a_table_of_everything_cross_whole_and_as_copies() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local w = pencere.worker.start("echo")
            local big = string.rep("\255\254\0\128abc", 150000)
            local back = w:call("echo", big)
            print(#big, back == big)
            local sent = { list = { 1, 2.5, 3 }, name = "x\0y", yes = true, nested = { a = { b = "c" } }, [10] = "ten" }
            local copy = w:call("echo", sent)
            print(copy ~= sent, copy.list[2], copy.name == "x\0y", copy.yes, copy.nested.a.b, copy[10], #copy.list)
            local changed = w:call("change", sent)
            print(sent.list[1], changed.list[1])
            print(w:call("echo"), w:call("echo", false))
            w:stop()
            "#,
        ),
        (
            "echo.lua",
            r#"
            local echo = {}
            function echo.echo(params)
                return params
            end
            function echo.change(params)
                params.list[1] = 99
                return params
            end
            return echo
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "1050000\ttrue",
            "true\t2.5\ttrue\ttrue\tc\tten\t3",
            "1\t99",
            "nil\tfalse"
        ],
        "{printed}"
    );
}

#[test]
fn two_interpreters_run_two_calls_at_the_same_time() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("busy", { count = 2 })
            local done = task.all({
                function() return w:call("busy", { seconds = 0.5 }) end,
                function() return w:call("busy", { seconds = 0.5 }) end,
            })
            -- Each says from when to when it computed: the two overlap if they ran at the same time.
            -- (Each counted its half second on the other clock, the one that only goes on: the day's
            -- clock is not held to the last digit of it.)
            local a, b = done[1], done[2]
            print(a.to - a.from >= 0.4, b.to - b.from >= 0.4, a.from < b.to and b.from < a.to)
            -- The app ends with its workers running: they are stopped, and not waited for.
            task.spawn(function()
                w:call("busy", { seconds = 60 })
            end)
            "#,
        ),
        (
            "busy.lua",
            r#"
            local pencere = require("pencere")
            local busy = {}
            function busy.busy(params)
                local from = pencere.time.now()
                local started = pencere.time.monotonic()
                while pencere.time.monotonic() - started < params.seconds do
                end
                return { from = from, to = pencere.time.now() }
            end
            return busy
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(printed, "true\ttrue\ttrue\n");
}

#[test]
fn a_call_that_is_given_up_lets_go_of_what_it_waited_for_and_finishes_what_is_shielded() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("jobs")
            -- A call that waits for a program is given up: the program is gone when the call is.
            local pid, told = nil, task.event()
            local held = task.spawn(function()
                return pcall(w.call, w, "hold", nil, {
                    progress = function(value)
                        pid = value.pid
                        told:fire()
                    end,
                })
            end)
            if not pid then
                told:wait()
            end
            held:cancel({ wait = true })
            print("alive after", w:call("alive", pid))
            -- A call that is given up inside what is shielded finishes it, whole.
            local inside, entered = false, task.event()
            local shielded = task.spawn(function()
                return pcall(w.call, w, "shielded", nil, {
                    progress = function()
                        inside = true
                        entered:fire()
                    end,
                })
            end)
            if not inside then
                entered:wait()
            end
            shielded:cancel({ wait = true })
            w:call("go")
            print("shielded wrote", w:call("wrote"))
            w:stop()
            "#,
        ),
        (
            "jobs.lua",
            r#"
            local pencere = require("pencere")
            local jobs = {}
            local ended = pencere.task.event()
            local is_over = false
            local go = pencere.task.event()
            local wrote = nil
            local function over()
                is_over = true
                ended:fire()
            end
            function jobs.hold(_, job)
                pcall(pencere.process.run, {
                    argv = { "sh", "-c", "echo $$; exec sleep 100" },
                    on_stdout = function(line)
                        job:progress({ pid = tonumber(line) })
                    end,
                })
                over()
            end
            function jobs.alive(pid)
                if not is_over then
                    ended:wait()
                end
                return pencere.process.run({ "sh", "-c", "kill -0 " .. pid }).code == 0
            end
            function jobs.shielded(_, job)
                pcall(pencere.task.shield, function()
                    job:progress("in")
                    go:wait()
                    local n = 0
                    for i = 1, 1000 do
                        n = n + i
                    end
                    wrote = n
                end)
                over()
            end
            function jobs.go()
                go:fire()
            end
            function jobs.wrote()
                if not is_over then
                    ended:wait()
                end
                return wrote
            end
            return jobs
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(printed, "alive after\tfalse\nshielded wrote\t500500\n");
}

#[test]
fn a_call_that_swallows_the_end_asked_of_it_still_tells_how_it_ended() {
    // The hook raises in the call at once, and then at every call of its own once it has gone on for a
    // while: this call goes on until it has been raised in three times, and then returns. What the
    // worker does after that (tells the app how it ended) must not be raised in as well.
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("jobs")
            -- Whatever happens is told within the guard: a call that is never answered is a failure here,
            -- and does not hold the test.
            local ok, err = pcall(task.timeout, 10, w.call, w, "swallow", nil, {
                progress = function()
                    return false
                end,
            })
            print(ok, err.code)
            w:stop()
            "#,
        ),
        (
            "jobs.lua",
            r#"
            local jobs = {}
            function jobs.swallow(_, job)
                job:progress("go")
                local raised = 0
                while raised < 3 do
                    local ok = pcall(function()
                        local n = 0
                        for i = 1, 100000 do
                            n = n + i
                        end
                    end)
                    if not ok then
                        raised = raised + 1
                    end
                end
                return "done"
            end
            return jobs
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(printed, "false\tstopped\n");
}

#[test]
fn what_is_asked_of_a_worker_that_ends_itself_is_answered_whether_it_was_begun_or_not() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local worker, task = pencere.worker, pencere.task
            local w = worker.start("jobs")
            -- The thread computes while the three are asked of it; the first is then ended, and the next two
            -- come to it together: the first of them ends the worker, and the other was not begun.
            local spun = task.spawn(function()
                return pcall(w.call, w, "spin")
            end)
            local quit = task.spawn(function()
                return pcall(w.call, w, "quit")
            end)
            local echo = task.spawn(function()
                return pcall(w.call, w, "echo", "still there")
            end)
            spun:cancel()
            -- The guard is for a failure: a call that is never answered must not hold the test.
            local waited, ok, err = pcall(task.timeout, 10, echo.wait, echo)
            print(waited, ok, type(err) == "table" and err.code or err)
            w:stop()
            "#,
        ),
        (
            "jobs.lua",
            r#"
            local pencere = require("pencere")
            local jobs = {}
            function jobs.spin()
                while true do
                end
            end
            function jobs.quit()
                pencere.exit()
            end
            function jobs.echo(params)
                return params
            end
            return jobs
            "#,
        ),
    ]);
    outcome(&exit, &printed);
    assert_eq!(printed, "true\tfalse\tclosed\n");
}
