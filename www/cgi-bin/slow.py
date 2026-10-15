#!/usr/bin/env python3
import time

# Sleeps longer than the CGI timeout (5 s): the server answers 504.
time.sleep(10)
print("Content-Type: text/plain")
print()
print("too late")
