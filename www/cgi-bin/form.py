#!/usr/bin/env python3
import html
import os
import sys
from urllib.parse import parse_qs

print("Content-Type: text/html; charset=utf-8")
print()
print("<!DOCTYPE html><html><head><title>Form CGI</title></head><body>")
if os.environ.get("REQUEST_METHOD") == "POST":
    fields = parse_qs(sys.stdin.read())
    name = html.escape(fields.get("name", [""])[0])
    message = html.escape(fields.get("message", [""])[0])
    print(f"<h1>Thanks, {name}!</h1><p>Your message: {message}</p>")
    print('<p><a href="/cgi-bin/form.py">Send another</a></p>')
else:
    print("<h1>Send a message</h1>")
    print('<form method="post" action="/cgi-bin/form.py">')
    print('<input name="name" placeholder="Your name"> ')
    print('<input name="message" placeholder="Message"> ')
    print("<button>Send</button></form>")
print('<p><a href="/">Back to home</a></p></body></html>')
