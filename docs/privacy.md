# Privacy and crash reports

Graphrt Desktop sends no telemetry. Agents, runs, recordings, keys and settings are saved
on your computer. This page says what leaves it, when, and where it goes. In Graphrt
Studio the app runs on a server of your team, and "your computer" on this page means that
server.

## What leaves your computer

- **AI models**: what your agents and the builder ask goes to the AI provider you
  connected. With Graphrt Credit it goes through the Graphrt router (`api.graphrt.com`),
  see [graphrt-credit.md](graphrt-credit.md). With Ollama it stays on your computer.
- **Sites, apps and plugins**: an agent sends them what its steps say.
- **What you share yourself**: an agent you put online, push to GitHub or share with a
  team. A shared agent (its name, description, steps and layout) is kept in step on the
  team server, which is Graphrt's hosted server unless your company runs its own, see
  [teams.md](teams.md).
- **Graphrt services**, described below: the plugin search of the builder, the search box
  on the Plugins page, prices and the comparison of cheaper models.

## Plugin search in the builder

When you describe an agent or type a change in the chat, the builder looks for plugins
that fit. It asks the Graphrt marketplace service (`plugins.graphrt.com`). Only words you
typed go there:

- the description you typed on **New agent**, and your answer when the builder asked a
  question before it built the agent
- a chat message you typed, also when files are attached to it. Only the message goes,
  not the saved description of the agent

Before it leaves the computer, the text is cut to 300 characters, and Graphrt takes out
what it recognizes as web addresses (starting with `https://` or `www.`), email
addresses, file paths, numbers of six digits or more and quoted passages longer than 40
characters. Everything else you typed is sent as you typed it, also a file name, a short
number or the name of a customer. When some plugins exist only as a pre-release, the same
text is sent twice, once for each list. One build can ask more than once, for example
for the question before the build and then for the build itself. The request also says
how many plugins it wants, the release channel, the platform and the app version.

What is not sent: the files you attach, their names and what is in them, workflow inputs,
run results, keys and secrets, the list of your installed plugins, and any user id.

Text the app writes itself never goes to this service. That covers the repair after a
failed test run, the repair after the comparison with an example result, the fix after
the check against your request, a step or team member added with a button, the check of
a step that calls a web service without a plugin, and a message the app put in the chat
box for you (**Fix it in chat** and the like) until you empty the box. For these the
builder matches words against the plugins on this computer and the saved catalog.

What happens to it on the other side:

- the service turns the shortened request into an embedding with a model on Amazon
  Bedrock in AWS Singapore (`ap-southeast-1`) to rank the plugins
- the service does not store the request and does not write it to its application logs
- the CloudFront access logs of AWS keep the IP address of every request to
  `plugins.graphrt.com` for 7 days. That is true for all requests to that address,
  including the catalog download, not only this one. The request text is in the body of a
  POST, which is not part of those logs

Answers are kept on your computer, so the same text is normally not sent again for 24
hours. A new version of the plugin catalog asks again.

Turn it off in **Settings > Privacy and data > Find plugins with the Graphrt
marketplace**. Then none of your text is sent to this service, and the builder matches
your words against the plugins on this computer and the saved catalog, which finds fewer
plugins and copes less well with everyday Indonesian. It does the same when the service
cannot be reached. The plugin catalog itself is still downloaded from
`plugins.graphrt.com` when the builder works. That request carries no text from you.
Graphrt Studio has no switch for this in the app.

## The search box on the Plugins page

The search box on the **Plugins** page is separate. The words you type there go to
`plugins.graphrt.com` as part of the address of the request, to put the list in order,
so they can be in the access logs described above. The switch of the builder does not
change that.

## What a run costs, and cheaper models

Prices come from the Graphrt router (`api.graphrt.com`, or the router set in your
settings). It answers only with a Graphrt sign in, which goes along with every request. In
Graphrt Studio the team and the member go along too.

- **Estimate the cost** sends, for each call to an AI model of the newest recorded run,
  the name of the model, its output limit and its token counts. For a call without token
  counts it sends text of the same length made of the letter x, so only the length of the
  prompt leaves. Without a recorded run it sends, per step that calls a model, the model,
  how long the instructions are, the most the model may write and how often it may be
  called. Instructions, answers, inputs, files, tool results and step names are not sent.
- **See which cheaper models to try** sends the same names and sizes, the most the test
  may cost and how many models to try.
- **Try them on this run** first shows what will be sent and to whom, and runs only after
  you agree, every time. Then the chosen models do the work of the run again. Every step
  that calls a model is moved to the AI provider of the first model call of the recorded
  run, which the question names, and that provider gets the instructions and data of the
  run, as in any run. With Graphrt Credit that goes through the router. When a cheaper model writes something
  else, steps that send or save run for real with the new text, for example an email or a
  message. Afterwards the router compares the answers. For that it gets the AI answers of
  the recorded run and of the models tried, the tools the AI asked for and what it filled
  in, the step names, the model names and the token counts. The answers can hold names,
  figures and text from your files. It does not get the instructions, the inputs, the
  files or what the tools answered for this comparison. Before they are sent, the saved
  secrets of 8 characters or more that Graphrt recognizes are taken out of the answers
  and the tool calls once more.
- For an agent on Graphrt Credit the app asks for the price of a model it does not know
  yet, before a run or before it goes online. Only the name of the model is sent.

Versions 0.4.6 to 0.4.13 sent the whole recording of the run (instructions, answers, tool
results and text from documents, with known secrets removed) with **Estimate the cost**
and with **See which cheaper models to try**, without saying so.

## Recordings of runs

A recording keeps what a run asked the AI models and the tools and what came back. It is
off by default (**Settings > Privacy and data > Keep a recording of every run**), and you
can also record one run. Recordings are saved in `recordings/` in the app data folder.
When a recording is written, keys and tokens Graphrt recognizes, and the saved secrets of
8 characters or more, are removed. Text from a recording leaves your computer in two
cases: the comparison of cheaper models above, after you agree, and **Look for a fix** on
a failed run, which sends the steps of the agent, the error and up to six short samples of
the data of the run to your AI model.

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

No crash report is sent anywhere. In **Settings > Privacy and data > Crash reports** you can
view each report exactly as stored, export them all to one `.json` file or delete them.
After a crash, the next launch shows a small notice with **View** and **Dismiss**.

If you turn on **Help improve graphrt: offer to share crash reports** (off by default),
the notice also offers **Open a GitHub issue**: it opens a new issue in your browser with
a title and a short summary filled in, which you can edit before you submit it, or close.

## Report a problem

**Report a problem** sits in the sidebar above Settings, in **Settings > About**, on the
error screen, on a failed run and in the notice after a crash. The app does not send the
report: it opens one of these and you send the report yourself.

- **Open the report form**: `https://console.graphrt.com/report` in your browser, with
  the technical data after `#` of the address (the part a browser never sends to a
  server): the product, the app version, the system, the processor architecture, the
  screen and, from the crash notice, the crash report's number. The screen is the name
  of the page (`/agents/:agentId/steps`), never its address, so agent names and ids stay
  on this computer. The form never fills in its text box from the link. It needs a
  Graphrt account.
- **Send by email**: without a Graphrt account, your mail app opens a message to
  `hello@graphrt.com` with the same lines filled in.
- **Copy details**: without internet, the same lines and the form's link go to the
  clipboard.
- **Open a GitHub issue**: a new public issue with the version, system and screen.
  Everyone can read it.

The link is built and checked in the app's Rust side: only the report form and the
support address can be opened, and each value must have the shape the form expects. No
agent content, prompts, file names, user names, folders, keys, emails, team names or
error messages go in it. Graphrt Studio opens the same form as Studio, with only the
screen.
