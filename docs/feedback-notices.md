# Feedback notices

Once in a while, after a command finishes, Cassiopeia prints a short note that asks how you use it and where to reply. This page explains when the note appears, what Cassiopeia keeps on your machine to schedule it, and how to turn it off.

## What a notice looks like

A notice is three lines on standard error, printed after the command's own output and a blank line:

~~~text
Running Cassiopeia in production, or planning to? A short note on your setup helps us decide what to harden.
Find us on GitHub Discussions at https://github.com/vela-tools/cassiopeia/discussions or write to us privately at <mailbox>
Hide these messages: cassiopeia feedback off
~~~

The first line asks one question. The second line names two places to reply: the public [discussions](https://github.com/vela-tools/cassiopeia/discussions), and a private mailbox for anything you cannot share in public, such as work done inside a company. The notice itself shows the mailbox address. The third line is always the same and tells you how to turn notices off.

Replying is always your own act. A person reads every reply, and writing to the mailbox never signs you up to a mailing list.

Bug reports belong in the [issue tracker](https://github.com/vela-tools/cassiopeia/issues), not in a reply to a notice.

## Nothing is sent

Notices are local text. Cassiopeia makes no network request for them, creates no identifier, and reports no count anywhere. The only state is one small file on your machine, described below.

## When a notice appears

A notice appears only when all of these hold:

- Notices are not turned off, either with `cassiopeia feedback off` or through the environment.
- Standard error is a terminal, so a person can read the notice. Piped, redirected, and captured output never gets one.
- The `CI` environment variable is unset or empty.
- `TERM` is not `dumb`.
- The command is a short one a person runs by hand, and it succeeded without being stopped.
- At least 5 such runs have completed.
- At least 21 days have passed since the last notice.

A daily user therefore sees at most one notice every three weeks, and never during their first few runs.

Some commands never end with a notice: a `map` run with a schedule or a `--manifest`, `explorer`, `wizard`, `bugreport`, and `feedback` itself. A failed command never shows one either, and neither does a command stopped with Ctrl-C or a stop signal, even though a stopped run exits with success. Neither is counted.

Runs are counted only while a notice could be seen. A run in continuous integration, with standard error redirected, or with notices turned off is not counted, and does not write the state file. Unless `cassiopeia feedback off` is what turned notices off, such a run does not even read it.

The notices walk through a fixed list of questions, so every question is asked once before any repeats.

## The state file

Cassiopeia keeps one JSON file, `feedback-notices.json`, in its state directory, next to the `logs` folder. In a container it is `/var/log/cassiopeia/feedback-notices.json`. `cassiopeia feedback status` prints the exact path.

The file holds four fields and nothing else:

~~~json
{
  "preference": "enabled",
  "runs_completed": 5,
  "last_shown": "2026-11-16T09:00:00Z",
  "notices_shown": 3
}
~~~

- `preference`: `enabled` or `disabled`, as set by `cassiopeia feedback on` and `cassiopeia feedback off`.
- `runs_completed`: the number of counted runs. It stops at 5, the number the first notice waits for, so the file is not rewritten on every run after that.
- `last_shown`: when the last notice appeared, or `null` if none has.
- `notices_shown`: how many notices have appeared, which picks the next question.

Cassiopeia writes the file atomically, so a reader never sees a partial file. If the file cannot be read or written, the command still succeeds and no notice appears. Deleting the file starts the count over.

Beside the state file, Cassiopeia keeps an empty `feedback-notices.lock`. A command holds a lock on it from reading the state to writing it back, so two commands at once never write over each other. A run that ends while another command holds the lock, such as `cassiopeia feedback off` recording the preference, does not wait for it: it exits at once, shows no notice, is not counted, and cannot turn notices back on. `cassiopeia feedback on` and `off` wait for the lock. Leave the lock file in place.

A damaged file, one that holds no feedback notice state, such as a file edited by hand or saved in an encoding other than UTF-8, as Notepad's UTF-16, is left as it is by every run, so it silences notices instead of resetting their schedule. `cassiopeia feedback status` says what is wrong with it, and `cassiopeia feedback on` or `cassiopeia feedback off` replaces it with a fresh state that records the choice, counting runs from zero again.

## Turning notices off

Run:

~~~bash
cassiopeia feedback off
~~~

Notices stop for good, with no prompt and no second step. `cassiopeia feedback on` allows them again, keeping the counts.

To turn notices off without writing the state file, for a container or a fleet of machines, set the environment variable:

~~~bash
CASSIOPEIA_FEEDBACK_NOTICES=off
~~~

`disabled` works too, in any case. Any other value, or none, leaves notices to the state file. Cassiopeia does not read `DO_NOT_TRACK`: that variable switches off telemetry, and Cassiopeia has none to switch off.

## Checking the status

`cassiopeia feedback status` prints whether notices are on, the counts, the environment's opt-out, whether the next notice is due or what holds it back, and the state file's path:

~~~text
feedback notices · enabled
runs 3 of 5 · last shown never · notices shown 0
environment notices allowed
next notice held back, too few runs
state file /home/user/.local/state/cassiopeia/feedback-notices.json
~~~

Asking for the status is not a run: it counts nothing and writes nothing.

For a damaged state file, the status names the problem in place of the counts, and the commands that replace the file:

~~~text
feedback notices · damaged
environment notices allowed
next notice held back until cassiopeia feedback on or off replaces the state file
state file /home/user/.local/state/cassiopeia/feedback-notices.json
problem key must be a string at line 1 column 3
~~~
