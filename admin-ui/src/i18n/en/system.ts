import { plurals } from "../format";

const n = plurals("en");

export default {
  settings: {
    title: "Settings",
    intro: "Common for all stores. Settings of modules are on the pages of the modules.",
    saved: "The settings have been saved",
    security: "Security",
    mfaRequired: "Demand two-factor sign-in for strong rights",
    mfaRequiredHint: "Without it nobody can manage employees, keys, secrets and modules, even with a suitable role.",
    mfaOffTitle: "Stop demanding two-factor sign-in?",
    mfaOffText: "One stolen password will then be enough to install a module or create a new employee with full access.",
    mfaOffAction: "Stop demanding",
    backup: "Backups",
    backupAbout: "The database, files and packages of modules in one encrypted archive.",
    when: "How often",
    modes: { daily: "Every day", weekly: "Once a week", custom: "By my own schedule", off: "Never" },
    time: "Time",
    timeHint: (local: string) => `In UTC. That is ${local} by your clock.`,
    weekday: "Day of the week",
    cron: "Schedule in the cron format",
    cronHint:
      "Minute, hour, day of the month, month, day of the week — in UTC. For example, 30 3 * * 1-5 means 03:30 on weekdays.",
    badCron: "This is not a schedule in the cron format.",
    offWarning:
      "Without backups a broken disk or a mistake will take the shop with it. Turn them off only if something else makes copies.",
    keep: "How many copies to keep",
    keepHint: "From 1 to 365. Older ones are deleted.",
    audit: "Activity log",
    keepDays: "How many days to keep the log",
    keepDaysHint: "From 30 to 3650. Older records are deleted for good.",
    range: (from: number, to: number) => `A whole number from ${from} to ${to}.`,
  },

  health: {
    title: "Health",
    intro: "Updates by itself every few seconds.",
    updated: (ago: string) => `Updated ${ago}`,
    okTitle: "Everything works",
    okText: "No failures, the queue is moving.",
    troubleTitle: "Something needs your attention",
    stuck: (time: string) =>
      `The queue is standing still, the longest wait: ${time}. Check that the server is running and not overloaded.`,
    failedCount: (c: number) =>
      n(c, {
        one: "# task has failed and is waiting for your decision.",
        other: "# tasks have failed and are waiting for your decision.",
      }),
    moduleTrouble: (names: string) => `Modules with problems: ${names}.`,
    backupFailed: "The last backup has failed.",
    backupOld: (ago: string) => `The last backup was made ${ago}.`,
    noBackup: "There are no backups yet. The first one will be made on schedule.",

    queue: "Queue",
    jobs: "Tasks waiting",
    events: "Events waiting",
    oldest: "Longest wait",

    failed: "Failed tasks",
    failedAbout: "They have used up all attempts. Fix the cause, then retry — or drop what is no longer needed.",
    noFailed: "Nothing has failed.",
    what: "Task",
    attempts: "Attempts",
    when: "When",
    error: "Error",
    event: (kind: string, who: string) => `Event ${kind} for ${who}`,
    retry: "Retry",
    drop: "Drop",
    dropTitle: "Drop this task?",
    dropText: "It will never be done. If other data depends on it, you will have to correct them by hand.",
    retried: "The task is in the queue again",
    dropped: "The task has been dropped",

    modules: "Modules",
    noModules: "No modules installed.",

    backup: "Last backup",
    backupStatuses: { running: "In progress", done: "Done", failed: "Failed" } as Record<string, string>,
    started: "Started",
    size: "Size",
    verified: "Verified",
    notVerified: "not yet",

    schedule: "Schedule",
    task: "Task",
    next: "Next run",
    last: "Last run",
    cron: "Cron, UTC",
    ofModule: (task: string, module: string) => `${task} (${module})`,
  },

  audit: {
    title: "Activity log",
    intro: "Who changed what and when. Records cannot be edited or deleted.",
    filtered: "Only what concerns:",
    showAll: "Show everything",
    empty: "No records",
    details: "Details",
    was: "was",
    became: "became",
    added: "added",
    removed: "removed",
    nothing: "empty",
    end: "That is all.",
  },
};
