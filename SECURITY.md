# Security

## Reporting a vulnerability

Please report security issues privately. Do not open a public issue.

Use GitHub's private vulnerability reporting on this repository: go to the
Security tab and choose "Report a vulnerability". That opens a private advisory
only the maintainer can see.

I will look at the report and reply as soon as I can. Once a fix is out I will
credit you in the advisory if you want.

## Running it with care

socat-rs connects whatever two addresses it is given. EXEC and SYSTEM run
commands, so anyone who can reach a listener in front of them can talk to
that command. Listeners accept connections from anyone who can reach the
port, and `TCP-LISTEN` binds to every address unless `bind=` is given.
`verify=0` turns off TLS certificate checks. Bind to 127.0.0.1 or a unix
socket when you only need local access.

## Supported versions

Only the latest release gets fixes.
