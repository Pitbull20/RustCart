# Security

Please do not open a public issue for a vulnerability. Use [private reporting](https://github.com/Pitbull20/RustCart/security/advisories/new) on GitHub. You will get an answer within a week.

There are no releases yet, so only the `main` branch gets fixes.

What we consider a vulnerability, among other things:

- a module reaches anything outside of its permissions: files, network, other tables, data of customers;
- a module slows down or stops the shop;
- a member of staff gets more rights than they were given;
- secrets or backups can be read without the master key.
