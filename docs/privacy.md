# Privacy and crash reports

Graphrt Desktop sends no telemetry. Agents, runs, keys and settings stay on your
computer unless you put an agent online yourself. The one exception that carries
text from you is the plugin search of the builder, described next, which you can turn
off.

## Plugin search in the builder

When you describe an agent or ask for a change, the builder looks for plugins that fit.
It asks the Graphrt marketplace service (`plugins.graphrt.com`) once per build or change.

What is sent:

- a shortened version of your request, at most 300 characters. Before it leaves the
  computer, Graphrt removes web addresses, email addresses, file paths, numbers of six
  digits or more (phone and account numbers) and quoted passages longer than 40
  characters. It takes the request, not attached files
- how many plugins it wants, and the platform and the app version (the catalog already
  filters on them)

What is not sent: file contents, file names, workflow inputs, keys and secrets, the list
of your installed plugins, or any user id.

What happens to it on the other side:

- the service turns the shortened request into an embedding with a model on Amazon
  Bedrock in AWS Singapore (`ap-southeast-1`) to rank the plugins
- the service does not store the request and does not write it to its application logs
- the CloudFront access logs of AWS keep the IP address of every request to
  `plugins.graphrt.com` for 7 days. That is true for all requests to that address,
  including the catalog download, not only this one. The request text is in the body of a
  POST, which is not part of those logs

Answers are kept on your computer for 24 hours, so the same request is not sent twice.

Turn it off in **Settings > Privacy and data > Find plugins with the Graphrt
marketplace**. Then nothing is sent, and the builder matches the words of your request
against the plugins on this computer and the saved catalog, which finds fewer plugins and
copes less well with everyday Indonesian. It does the same when the service cannot be
reached.

## The check for harmful plugins

When plugins or skills are installed, the app asks `plugins.graphrt.com` for its signed
list of releases at start and every 6 hours while it is open, to turn off a version that
was found to contain harmful software. The request carries nothing about you or your
plugins; the check against what is installed happens on your computer.

## Crash reports are local

When Graphrt crashes (a backend panic) or a screen hits an error it cannot handle, a
report is saved to `crash-reports/` in the app data folder (**Settings > Privacy and
data** shows where): one JSON file per crash, at most 50 (the oldest are deleted) and
64 KB each.

A report holds the app version, the system and architecture, the time, the error
message, where it happened (file and line, or the screen's route without its query
string), the thread and the backtrace or stack. Before it is written, Graphrt removes:

- your home folder (shown as `~`) and your account name
- keys and tokens: `Bearer ...`, `sk-...` and other provider key formats, `api_key=`,
  `token:`, `password=` and similar values, and long random-looking strings
- email addresses

Reports never contain your secrets, workflow inputs, run outputs or file contents.

Nothing is sent anywhere. In **Settings > Privacy and data > Crash reports** you can
view each report exactly as stored, export them all to one `.json` file or delete them.
After a crash, the next launch shows a small notice with **View** and **Dismiss**.

If you turn on **Help improve graphrt: offer to share crash reports** (off by default),
the notice also offers **Open a GitHub issue**: it opens a new issue in your browser with
a title and a short summary filled in, which you can edit before you submit it, or close.
