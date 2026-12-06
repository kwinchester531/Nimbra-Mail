#!/usr/bin/env python3
"""Follow-up check: after a flag change, when does UID FETCH ... (CHANGEDSINCE n) start
returning the message? Marks one message you have already read as unread, asks again
over about a minute, then marks it read again. Prints only numbers."""
import imaplib, getpass, re, sys, time

host = sys.argv[1] if len(sys.argv) > 1 else input("IMAP server (host or host:port): ").strip()
user = input("Email address: ").strip()
password = getpass.getpass("Password or app password (not shown): ")
name, _, port = host.partition(":")
M = imaplib.IMAP4_SSL(name, int(port or 993))
M.login(user, password)
if "ENABLE" in M.capabilities:
    M._simple_command("ENABLE", "CONDSTORE")

def select():
    M.select("INBOX")
    return int(M.untagged_responses.get("HIGHESTMODSEQ", [b"0"])[-1])

def uids(args, uid_range="1:*"):
    typ, data = M.uid("FETCH", uid_range, args)
    out = {}
    for d in data:
        line = d.decode() if isinstance(d, bytes) else (d[0].decode() if d else "")
        u = re.search(r"UID (\d+)", line or "")
        if u:
            ms = re.search(r"MODSEQ \((\d+)\)", line)
            out[int(u.group(1))] = (r"\Seen" in line, int(ms.group(1)) if ms else None)
    return out

before = select()
rows = uids("(UID FLAGS MODSEQ)")
target = max(u for u, (seen, _) in rows.items() if seen)
print("HIGHESTMODSEQ before:", before, "| test UID:", target)
M.uid("STORE", str(target), "-FLAGS.SILENT", r"(\Seen)")
start = time.time()
try:
  for wait in (0, 1, 3, 10, 30, 60):
      time.sleep(max(0, start + wait - time.time()))
      highest = select()
      mine = uids("(UID FLAGS MODSEQ)", str(target)).get(target)
      since_before = target in uids(f"(UID FLAGS) (CHANGEDSINCE {before})")
      since_lower = target in uids(f"(UID FLAGS) (CHANGEDSINCE {max(1, before - 100)})")
      one = target in uids(f"(UID FLAGS) (CHANGEDSINCE {before})", str(target))
      print(f"after {wait:>2}s: HIGHESTMODSEQ {highest} | its MODSEQ {mine[1]} | "
            f"CHANGEDSINCE before: {since_before} | before-100: {since_lower} | asked for it alone: {one}")
finally:
    M.uid("STORE", str(target), "+FLAGS.SILENT", r"(\Seen)")
print("marked read again:", uids("(UID FLAGS)", str(target))[target][0])
M.logout()
