#!/usr/bin/env python3
"""Checks how an IMAP server reports read/unread changes, the way Nimbra asks for
them (CONDSTORE: HIGHESTMODSEQ and CHANGEDSINCE). Prints only numbers: no subjects,
senders or content. Your password is asked for here and goes only to the server.

Part 1 only reads. Part 2 is optional (you answer y): it marks one message you have
already read as unread for a moment, then read again, leaving it as it was."""
import imaplib, getpass, re, sys

host = sys.argv[1] if len(sys.argv) > 1 else input("IMAP server (host or host:port): ").strip()
user = input("Email address: ").strip()
password = getpass.getpass("Password or app password (not shown): ")

def connect():
    name, _, port = host.partition(":")
    m = imaplib.IMAP4_SSL(name, int(port or 993))
    m.login(user, password)
    if "ENABLE" in m.capabilities and "CONDSTORE" in m.capabilities:
        m._simple_command("ENABLE", "CONDSTORE")
    return m

def select(m):
    m.untagged_responses.pop("HIGHESTMODSEQ", None)
    typ, data = m.select("INBOX")
    hms = m.untagged_responses.get("HIGHESTMODSEQ", [b"?"])[-1]
    return int(hms) if hms not in (b"?", None) and hms.isdigit() else None, int(data[0])

def fetch(m, args):
    typ, data = m.uid("FETCH", "1:*", args)
    rows = {}
    no_uid = 0
    for d in data:
        line = d.decode() if isinstance(d, bytes) else (d[0].decode() if d else "")
        if not line:
            continue
        u = re.search(r"UID (\d+)", line)
        if not u:
            no_uid += 1
            continue
        ms = re.search(r"MODSEQ \((\d+)\)", line)
        rows[int(u.group(1))] = (r"\Seen" in line, int(ms.group(1)) if ms else None)
    return rows, no_uid

M = connect()
print("capabilities:", " ".join(c for c in ("CONDSTORE", "QRESYNC", "ENABLE", "UIDPLUS", "MOVE") if c in M.capabilities))

print("\n--- Part 1 (read only) ---")
highest, exists = select(M)
print("SELECT INBOX: HIGHESTMODSEQ", highest, "| messages", exists)
rows, no_uid = fetch(M, "(UID FLAGS MODSEQ)")
mods = [ms for _, ms in rows.values() if ms is not None]
print("messages fetched:", len(rows), "| unread:", sum(1 for s, _ in rows.values() if not s),
      "| lines with no UID:", no_uid, "| lines with no MODSEQ:", len(rows) - len(mods))
if mods and highest:
    print("highest MODSEQ on a message:", max(mods), "| messages above HIGHESTMODSEQ:", sum(1 for x in mods if x > highest))
    top = sorted(mods)[-5:]
    since = top[0] - 1
    changed, _ = fetch(M, f"(UID FLAGS) (CHANGEDSINCE {since})")
    print(f"CHANGEDSINCE {since}: expected at least {len(top)}, got {len(changed)}")

if input("\nRun part 2 (mark one read message unread for a moment, then read again)? [y/N] ").strip().lower() == "y":
    print("\n--- Part 2 ---")
    target = max(u for u, (seen, _) in rows.items() if seen)
    print("test message UID:", target, "| its MODSEQ:", rows[target][1])
    before, _ = select(M)
    M.uid("STORE", str(target), "-FLAGS.SILENT", r"(\Seen)")
    same, _ = select(M)
    other = connect(); fresh, _ = select(other)
    after_rows, _ = fetch(M, "(UID FLAGS MODSEQ)")
    changed, _ = fetch(M, f"(UID FLAGS) (CHANGEDSINCE {before})") if before else ({}, 0)
    print("after marking unread: HIGHESTMODSEQ", before, "->", same, "(same connection) /", fresh, "(new connection)")
    print("  message now unread:", not after_rows[target][0], "| its MODSEQ:", after_rows[target][1],
          f"| CHANGEDSINCE {before} returns it:", target in changed)
    M.uid("STORE", str(target), "+FLAGS.SILENT", r"(\Seen)")
    final, _ = select(M)
    end_rows, _ = fetch(M, "(UID FLAGS MODSEQ)")
    print("after marking read again: HIGHESTMODSEQ", final, "| message read:", end_rows[target][0])
    other.logout()
M.logout()
