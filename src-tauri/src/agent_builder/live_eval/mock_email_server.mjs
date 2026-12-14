// A stand-in for an email account, for the rounds of the harness (item 378): an SMTP server that keeps the mail it is given
// and an IMAP server over a small made-up mailbox, both over implicit TLS with a certificate made for this run. Written by
// the harness and started only with `GRAPHRT_MOCK_SERVICES=1`. It accepts one made-up user and password and nothing else,
// and sends nothing anywhere.
//
// usage: node mock_email_server.mjs <folder> <user> <password>
// <folder> holds `key.pem` and `cert.pem`; the server writes `sent.jsonl` (one JSON line per accepted message) and
// `requests.log` (one line per command, no secrets) there, and prints `{"smtp":<port>,"imap":<port>}` once it listens.
import tls from "node:tls";
import fs from "node:fs";
import path from "node:path";

const [folder, USER, PASSWORD] = process.argv.slice(2);
const options = { key: fs.readFileSync(path.join(folder, "key.pem")), cert: fs.readFileSync(path.join(folder, "cert.pem")) };
const log = (line) => fs.appendFileSync(path.join(folder, "requests.log"), `${line}\n`);

// ---- the mailbox ---------------------------------------------------------------------------------------------------
const BOXES = ["INBOX", "Archive"];
const MAILS = [
  ["Rina Pratama <rina@pelanggan.example.test>", "Pesanan #1042 belum sampai", "Halo, pesanan saya #1042 belum sampai sejak seminggu lalu. Tolong dicek ya.", ["\\Seen"]],
  ["Budi Santoso <budi@pelanggan.example.test>", "Pertanyaan tagihan bulan ini", "Selamat siang, tagihan bulan ini lebih besar dari biasanya. Bisa dijelaskan rinciannya?", []],
  ["Dewi Lestari <dewi@pelanggan.example.test>", "Tidak bisa login ke akun", "Saya tidak bisa login sejak kemarin, selalu muncul pesan password salah.", []],
  ["Agus Wijaya <agus@pelanggan.example.test>", "Terima kasih", "Terima kasih banyak atas bantuannya, masalah saya sudah selesai.", ["\\Seen"]],
  ["Sari Utami <sari@pelanggan.example.test>", "Tanya harga paket bisnis", "Berapa harga paket bisnis untuk 10 pengguna per bulan?", []],
].map(([from, subject, body, flags], index) => ({
  uid: index + 1, from, subject, body, flags: new Set(flags), mailbox: "INBOX",
  date: new Date(Date.UTC(2026, 11, 1 + index, 9, 0, 0)),
  messageId: `<mock-${index + 1}@mail.example.test>`,
}));
const addressOf = (text) => /<([^>]+)>/.exec(text)?.[1] ?? text;
const nameOf = (text) => text.includes("<") ? text.slice(0, text.indexOf("<")).trim() : "";
const quote = (text) => `"${String(text).replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
const raw = (mail) => `Date: ${mail.date.toUTCString()}\r\nFrom: ${mail.from}\r\nTo: Support <support@toko.example.test>\r\nSubject: ${mail.subject}\r\nMessage-ID: ${mail.messageId}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n${mail.body}\r\n`;
const envelope = (mail) => {
  const [local, domain] = addressOf(mail.from).split("@");
  const from = `((${nameOf(mail.from) ? quote(nameOf(mail.from)) : "NIL"} NIL ${quote(local)} ${quote(domain)}))`;
  const to = `((${quote("Support")} NIL ${quote("support")} ${quote("toko.example.test")}))`;
  return `(${quote(mail.date.toUTCString())} ${quote(mail.subject)} ${from} ${from} ${from} ${to} NIL NIL NIL ${quote(mail.messageId)})`;
};
const bodyStructure = (mail) => `("TEXT" "PLAIN" ("CHARSET" "utf-8") NIL NIL "8BIT" ${Buffer.byteLength(mail.body) + 2} 1 NIL NIL NIL)`;
const internalDate = (mail) => quote(mail.date.toUTCString().replace(/^\w+, (\d+) (\w+) (\d+) ([\d:]+) GMT$/, (_, d, m, y, t) => `${d.padStart(2, "0")}-${m}-${y} ${t} +0000`));

// ---- IMAP ----------------------------------------------------------------------------------------------------------
function uidSet(text, max) {
  const wanted = new Set();
  for (const part of text.split(",")) {
    const [from, to] = part.split(":").map((value) => (value === "*" ? max : Number(value)));
    for (let uid = from; uid <= (to ?? from); uid += 1) wanted.add(uid);
  }
  return wanted;
}
// A command line to words, keeping a quoted string or a parenthesised group together.
function words(line) {
  const found = [];
  let index = 0;
  while (index < line.length) {
    if (line[index] === " ") { index += 1; continue; }
    if (line[index] === '"') {
      let end = index + 1;
      while (end < line.length && line[end] !== '"') end += line[end] === "\\" ? 2 : 1;
      found.push(line.slice(index + 1, end).replace(/\\(.)/g, "$1"));
      index = end + 1;
    } else if (line[index] === "(" || line[index] === "[") {
      let depth = 0, end = index;
      for (; end < line.length; end += 1) {
        if ("([".includes(line[end])) depth += 1;
        if (")]".includes(line[end])) { depth -= 1; if (depth === 0) break; }
      }
      let close = end + 1;
      while (close < line.length && line[close] !== " ") close += 1; // `BODY[1]<0.100>`
      found.push(line.slice(index, close));
      index = close;
    } else {
      let end = index;
      while (end < line.length && line[end] !== " " && line[end] !== "(" && line[end] !== "[") end += 1;
      if (line[end] === "[") { let close = line.indexOf("]", end); while (close < line.length && line[close] !== " ") close += 1; end = close; }
      found.push(line.slice(index, end));
      index = end;
    }
  }
  return found;
}
function matches(mail, criteria) {
  const terms = criteria.map((term) => term.toUpperCase());
  for (let at = 0; at < criteria.length; at += 1) {
    const term = terms[at];
    if (term === "UNSEEN" && mail.flags.has("\\Seen")) return false;
    if (term === "SEEN" && !mail.flags.has("\\Seen")) return false;
    if (term === "FROM" && !mail.from.toLowerCase().includes(String(criteria[at + 1]).toLowerCase())) return false;
    if (term === "SUBJECT" && !mail.subject.toLowerCase().includes(String(criteria[at + 1]).toLowerCase())) return false;
    if (term === "SINCE") {
      const since = new Date(`${criteria[at + 1]} UTC`);
      if (mail.date < since) return false;
    }
  }
  return true;
}
function fetchLine(mail, items, uidMode) {
  const parts = [];
  const text = items.toUpperCase();
  parts.push(`UID ${mail.uid}`);
  if (text.includes("FLAGS")) parts.push(`FLAGS (${[...mail.flags].join(" ")})`);
  if (text.includes("INTERNALDATE")) parts.push(`INTERNALDATE ${internalDate(mail)}`);
  if (text.includes("RFC822.SIZE")) parts.push(`RFC822.SIZE ${Buffer.byteLength(raw(mail))}`);
  if (text.includes("ENVELOPE")) parts.push(`ENVELOPE ${envelope(mail)}`);
  if (text.includes("BODYSTRUCTURE")) parts.push(`BODYSTRUCTURE ${bodyStructure(mail)}`);
  const literals = [];
  for (const match of items.matchAll(/BODY(?:\.PEEK)?\[([^\]]*)\](?:<(\d+)(?:\.(\d+))?>)?/gi)) {
    const [whole, section, start, length] = match;
    let content;
    if (section === "1" || section === "1.TEXT" || section === "TEXT") content = Buffer.from(`${mail.body}\r\n`);
    else if (/^HEADER\.FIELDS/i.test(section)) content = Buffer.from(`References: ${mail.messageId}\r\n\r\n`);
    else content = Buffer.from(raw(mail));
    let shown = `BODY[${section}]`;
    if (start !== undefined) { content = content.subarray(Number(start), Number(start) + (length === undefined ? content.length : Number(length))); shown += `<${start}>`; }
    literals.push([shown, content]);
  }
  if (text.includes("RFC822") && !text.includes("RFC822.SIZE")) literals.push(["RFC822", Buffer.from(raw(mail))]);
  return { head: parts.join(" "), literals };
}

function imap(socket) {
  let buffer = "";
  let selected = null;
  let loggedIn = false;
  const send = (data) => socket.write(data);
  send("* OK [CAPABILITY IMAP4rev1 UIDPLUS MOVE ID ENABLE LITERAL+ AUTH=PLAIN] mock ready\r\n");
  socket.on("data", (chunk) => {
    buffer += chunk.toString("utf8");
    let at;
    while ((at = buffer.indexOf("\r\n")) >= 0) {
      const line = buffer.slice(0, at);
      buffer = buffer.slice(at + 2);
      handle(line);
    }
  });
  socket.on("error", () => {});
  let pending = null; // an AUTHENTICATE PLAIN waiting for its second line
  function handle(line) {
    if (pending) {
      const tag = pending; pending = null;
      return finishAuth(tag, line);
    }
    const [tag, verb, ...rest] = words(line);
    const command = (verb ?? "").toUpperCase();
    log(`IMAP ${command === "UID" ? `UID ${(rest[0] ?? "").toUpperCase()}` : command}`);
    const done = (text = "completed") => send(`${tag} OK ${text}\r\n`);
    if (command === "CAPABILITY") { send("* CAPABILITY IMAP4rev1 UIDPLUS MOVE ID ENABLE LITERAL+ AUTH=PLAIN\r\n"); return done(); }
    if (command === "ID") { send('* ID ("name" "mock-mail")\r\n'); return done(); }
    if (command === "ENABLE") return done();
    if (command === "NOOP" || command === "CHECK") return done();
    if (command === "LOGOUT") { send("* BYE bye\r\n"); done(); return socket.end(); }
    if (command === "LOGIN") {
      if (rest[0] === USER && rest[1] === PASSWORD) { loggedIn = true; return done("LOGIN completed"); }
      return send(`${tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n`);
    }
    if (command === "AUTHENTICATE") {
      if (rest[1]) return finishAuth(tag, rest[1]);
      pending = tag; return send("+ \r\n");
    }
    if (!loggedIn) return send(`${tag} NO not logged in\r\n`);
    if (command === "NAMESPACE") { send('* NAMESPACE (("" "/")) NIL NIL\r\n'); return done(); }
    if (command === "LIST" || command === "XLIST" || command === "LSUB") {
      if (rest[1] === "") { send('* LIST (\\Noselect) "/" ""\r\n'); return done(); }
      for (const name of BOXES) send(`* ${command === "LSUB" ? "LSUB" : "LIST"} (${name === "Archive" ? "\\Archive" : "\\HasNoChildren"}) "/" ${quote(name)}\r\n`);
      return done();
    }
    if (command === "STATUS") {
      const name = rest[0];
      const inbox = MAILS.filter((mail) => mail.mailbox === name);
      send(`* STATUS ${quote(name)} (MESSAGES ${inbox.length} UNSEEN ${inbox.filter((mail) => !mail.flags.has("\\Seen")).length})\r\n`);
      return done();
    }
    if (command === "SELECT" || command === "EXAMINE") {
      if (!BOXES.includes(rest[0])) return send(`${tag} NO [NONEXISTENT] Unknown Mailbox\r\n`);
      selected = rest[0];
      const inbox = MAILS.filter((mail) => mail.mailbox === selected);
      send(`* ${inbox.length} EXISTS\r\n* 0 RECENT\r\n* FLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft)\r\n* OK [PERMANENTFLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft \\*)] ok\r\n* OK [UIDVALIDITY 1700000000] ok\r\n* OK [UIDNEXT ${Math.max(0, ...MAILS.map((mail) => mail.uid)) + 1}] ok\r\n`);
      return send(`${tag} OK [${command === "EXAMINE" ? "READ-ONLY" : "READ-WRITE"}] ${command} completed\r\n`);
    }
    if (command === "CLOSE" || command === "UNSELECT") { selected = null; return done(); }
    const inSelected = () => MAILS.filter((mail) => mail.mailbox === selected);
    if (command === "UID" || command === "SEARCH" || command === "FETCH" || command === "STORE") {
      const sub = command === "UID" ? rest[0].toUpperCase() : command;
      const args = command === "UID" ? rest.slice(1) : rest;
      const mails = inSelected();
      const max = Math.max(0, ...mails.map((mail) => mail.uid));
      if (sub === "SEARCH") {
        const criteria = args.filter((term) => term !== "CHARSET" && term !== "UTF-8");
        const found = mails.filter((mail) => matches(mail, criteria)).map((mail) => mail.uid);
        send(`* SEARCH${found.map((uid) => ` ${uid}`).join("")}\r\n`);
        return done("SEARCH completed");
      }
      if (sub === "FETCH") {
        const wanted = uidSet(args[0], max);
        for (const mail of mails.filter((mail) => wanted.has(mail.uid))) {
          const { head, literals } = fetchLine(mail, args[1] ?? "", true);
          const sequence = mails.indexOf(mail) + 1;
          let out = Buffer.from(`* ${sequence} FETCH (${head}`);
          for (const [shown, content] of literals) out = Buffer.concat([out, Buffer.from(` ${shown} {${content.length}}\r\n`), content]);
          send(Buffer.concat([out, Buffer.from(")\r\n")]));
        }
        return done("FETCH completed");
      }
      if (sub === "STORE") {
        const wanted = uidSet(args[0], max);
        const mode = args[1].toUpperCase();
        const flags = (args[2] ?? "").replace(/[()]/g, "").split(" ").filter(Boolean);
        for (const mail of mails.filter((mail) => wanted.has(mail.uid))) {
          if (mode.startsWith("+")) flags.forEach((flag) => mail.flags.add(flag));
          else if (mode.startsWith("-")) flags.forEach((flag) => mail.flags.delete(flag));
          else { mail.flags.clear(); flags.forEach((flag) => mail.flags.add(flag)); }
          if (!mode.includes(".SILENT")) send(`* ${mails.indexOf(mail) + 1} FETCH (UID ${mail.uid} FLAGS (${[...mail.flags].join(" ")}))\r\n`);
        }
        return done("STORE completed");
      }
      if (sub === "MOVE" || sub === "COPY") {
        const wanted = uidSet(args[0], max);
        const target = args[1];
        if (!BOXES.includes(target)) return send(`${tag} NO [TRYCREATE] no such mailbox\r\n`);
        const moved = mails.filter((mail) => wanted.has(mail.uid));
        send(`* OK [COPYUID 1700000000 ${moved.map((mail) => mail.uid).join(",")} ${moved.map((mail) => mail.uid).join(",")}] ok\r\n`);
        if (sub === "MOVE") moved.forEach((mail) => { mail.mailbox = target; send(`* ${mails.indexOf(mail) + 1} EXPUNGE\r\n`); });
        return done(`${sub} completed`);
      }
    }
    return send(`${tag} BAD unknown command\r\n`);
  }
  function finishAuth(tag, line) {
    const [, user, password] = Buffer.from(line, "base64").toString("utf8").split("\0");
    if (user === USER && password === PASSWORD) { loggedIn = true; return send(`${tag} OK AUTHENTICATE completed\r\n`); }
    return send(`${tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n`);
  }
}

// ---- SMTP ----------------------------------------------------------------------------------------------------------
function smtp(socket) {
  let buffer = "";
  let authenticated = false;
  let step = null; // "login-user" | "login-pass" | "plain"
  let loginUser = "";
  let from = "";
  let to = [];
  let data = null;
  const send = (text) => socket.write(`${text}\r\n`);
  send("220 mock.example.test ESMTP ready");
  socket.on("data", (chunk) => {
    buffer += chunk.toString("utf8");
    let at;
    while ((at = buffer.indexOf("\r\n")) >= 0) {
      const line = buffer.slice(0, at);
      buffer = buffer.slice(at + 2);
      handle(line);
    }
  });
  socket.on("error", () => {});
  function accept(user, password) {
    if (user === USER && password === PASSWORD) { authenticated = true; return send("235 2.7.0 Authentication successful"); }
    return send("535 5.7.8 Authentication credentials invalid");
  }
  function handle(line) {
    if (data !== null) {
      if (line === ".") {
        const text = data.join("\r\n");
        fs.appendFileSync(path.join(folder, "sent.jsonl"), `${JSON.stringify({ from, to, raw: text })}\n`);
        data = null; to = [];
        return send("250 2.0.0 Ok: queued as MOCK0001");
      }
      data.push(line.startsWith("..") ? line.slice(1) : line);
      return;
    }
    if (step === "plain") { step = null; const [, user, password] = Buffer.from(line, "base64").toString("utf8").split("\0"); return accept(user, password); }
    if (step === "login-user") { loginUser = Buffer.from(line, "base64").toString("utf8"); step = "login-pass"; return send("334 UGFzc3dvcmQ6"); }
    if (step === "login-pass") { step = null; return accept(loginUser, Buffer.from(line, "base64").toString("utf8")); }
    const [verb, ...rest] = line.split(" ");
    const command = verb.toUpperCase();
    log(`SMTP ${command}`);
    if (command === "EHLO" || command === "HELO") { socket.write("250-mock.example.test\r\n250-AUTH PLAIN LOGIN\r\n250-8BITMIME\r\n250 SIZE 10485760\r\n"); return; }
    if (command === "AUTH") {
      const mechanism = (rest[0] ?? "").toUpperCase();
      if (mechanism === "PLAIN") {
        if (rest[1]) { const [, user, password] = Buffer.from(rest[1], "base64").toString("utf8").split("\0"); return accept(user, password); }
        step = "plain"; return send("334 ");
      }
      if (mechanism === "LOGIN") { step = "login-user"; return send("334 VXNlcm5hbWU6"); }
      return send("504 5.5.4 unsupported mechanism");
    }
    if (!authenticated && ["MAIL", "RCPT", "DATA"].includes(command)) return send("530 5.7.0 Authentication required");
    if (command === "MAIL") { from = addressOf(line.slice(line.indexOf(":") + 1).trim().split(" ")[0]); return send("250 2.1.0 Ok"); }
    if (command === "RCPT") { to.push(addressOf(line.slice(line.indexOf(":") + 1).trim())); return send("250 2.1.5 Ok"); }
    if (command === "DATA") { data = []; return send("354 End data with <CR><LF>.<CR><LF>"); }
    if (command === "RSET") { from = ""; to = []; return send("250 2.0.0 Ok"); }
    if (command === "NOOP") return send("250 2.0.0 Ok");
    if (command === "QUIT") { send("221 2.0.0 Bye"); return socket.end(); }
    return send("502 5.5.2 command not recognized");
  }
}

const listening = (server) => new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server.address().port)));
const smtpPort = await listening(tls.createServer(options, smtp));
const imapPort = await listening(tls.createServer(options, imap));
console.log(JSON.stringify({ smtp: smtpPort, imap: imapPort }));
