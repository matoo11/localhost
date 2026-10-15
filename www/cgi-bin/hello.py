#!/usr/bin/env python3
import os

print("Content-Type: text/html; charset=utf-8")
print()
print("<!DOCTYPE html><html><head><title>Hello CGI</title></head><body>")
print("<h1>Hello from Python CGI</h1><ul>")
for name in ["REQUEST_METHOD", "QUERY_STRING", "PATH_INFO", "SCRIPT_NAME", "HTTP_COOKIE"]:
    print(f"<li>{name} = {os.environ.get(name, '')}</li>")
print("</ul><p><a href=\"/\">Back to home</a></p></body></html>")
