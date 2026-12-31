# The Inbox

Open `/inbox` to see [CI insights](ci-insights.md) across projects. **Check now** runs the insight
sweep and reports how many insights it created or updated. **Checks** shows the last successful
sweep. If the sweep fails, it shows when the failure started and the latest error.

## Trays

| Tray | What goes there |
| --- | --- |
| **Needs you** | Suggestions without an issue, failed fixes and checks that need a decision |
| **In flight** | Filed issues and fixes that garimpo is measuring |
| **Snoozed** | Suggestions you set aside for a day, a week or 30 days |
| **Done** | Fixed, resolved and dismissed insights, including ones that stopped on their own |

Snoozing takes the suggestion out of **Act now** too. It returns when the time is up if the
problem is still open. An insight that stops before anyone starts it appears under **Stopped on
its own** for a day. Open **Done** for older ones.

Group insights by goal or project. The inbox sorts open items by grade, then state, score and
age. **Done** shows the latest changes first. The filters, search and selected tray are in the
URL, so you can bookmark a view.

## Grades

| What garimpo saw | Grade |
| --- | --- |
| A fix made the problem worse | Critical |
| A fuzz crash, or a problem that returned after a fix | High |
| A flaky check, high crash rate, slower fuzzing, long queue wait or trace anomaly | Medium |
| An insight a person wrote | Medium |
| Other improvements, including slow checks and surviving mutants | Low |

When a fix fails to solve the problem, garimpo raises the grade one level. Expand the row to see
the reason, set a grade or go back to the rules. If the rules raise the grade after you set it,
garimpo uses the higher of the two. The audit log records each change.

## Act Now

Critical items in **Needs you** and **In flight** appear above the groups, oldest first. The lane
ignores the filters and search. The navigation badge counts these items across projects.

## One Page for Each Item

Open `/inbox/insight/<id>` to see the problem, why it matters and what to try. The page links each
claim to its evidence. **Activity** shows what changed, who acted and which issue and pull request
are attached. You can mark an insight useful with the heart.

The rules suggest up to three solutions. When garimpo has no solution, the page gives you the
evidence and a place to start. Review and edit the brief before clicking **Start**. The button
says which repository will receive the issue or which existing issue it will reopen. You can
also copy the brief.

**Archive** dismisses the insight. Choose *not worth it*, *expected* or *wrong* and optionally
leave a note.

## Did the Fix Work?

Before starting, review the metric, threshold and time window. You can change the comparison,
threshold and watch time. The window must be long enough to measure the insight.

The `follow-issues` cron follows the issue and the pull requests that close it. The check starts
when a closing pull request merges. garimpo compares its own measurements before and after the
merge. If it cannot establish the merge, the page explains why. Use **Check now** on the item
to start measuring from now.

The result shows the readings and the verdict, **Fixed**, **Not fixed**, **Worse** or **Can't
tell**. You can override the verdict. Commenting on the issue or reopening it takes a separate
click.

## Old Addresses

`/insights` opens the inbox and keeps the project and stage filters. `/insights?focus=<id>`
opens that insight. The [MCP tools](mcp.md#list_inbox) expose the list and details for reading.
