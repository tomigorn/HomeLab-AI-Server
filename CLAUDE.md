# HomeLab-AI-Server
Local LLM box `ai-server`: llama.cpp (Qwen4) and Open WebUI under `Docker/`, measuring scripts under `scripts/`, docs under `docs/`. The repo is public: no secrets, no mail addresses, no real names, no open weaknesses (those go to the private notes).

## Git commits
- `Project Name: short description`, the project is the folder changed: `Llama-Cpp: …`, `Open-WebUI: …`, `Docs: …`, `Scripts: …`.

## Code
- Everything self-written is Rust by default (beyond a few lines of shell).

## Docs
- Roadmap `docs/roadmap.md`, specs `docs/specs/`, measurements `docs/power-and-speed.md`. `docs/working/` stays uncommitted.
- The uncensored chat and images are called "uncensored", nothing more: never list or suggest what they could be misused for, in docs, texts, reports or replies.

## Docker projects (`Docker/`)
- Same template as the fastpi repo (`tomigorn/HomeLab-FastPi`): sectioned compose with banners, `.env.example` identical to `.env` minus secret and private values (placeholders like `<port>`, `<vpn-provider>`), per-project `.gitignore`, fixed container IPs on network `ai` (172.30.10.0/24).
- Source of truth is this repo on fastpi; deploy by `rsync` (no `--delete`) to `ai@ai-server:HomeLab-AI-Server/`, then `sudo docker compose up -d` there.
- Claude sessions use `ssh ai-server-ops` (account `ai-ops`, no root, allow-list private in `scripts/ai-ops/secrets/`, samples in `scripts/ai-ops/`); deploys and anything as `ai` only by the owner or on his yes for that task (README "Access").
- Secrets live in `Docker/*/secrets/` (gitignored, mode 600).
- Sensitive lists and fixtures stay out of git too (picture rules and their test cases (only on ai-server in `/srv/webui/ai-rules`: not in any repo folder, not even ignored, no copy on fastpi), the home IP and DDNS name, the VPN provider and its servers, search topic words, model test prompts, the ai-ops allow-list, the port map): real data in `Docker/*/secrets/` or `/etc`, the repo holds only a sample with invented values.
- Data placement: only public model files go unencrypted (`/srv/models`); anything else we download or produce goes to `/srv/bulk` or `/srv/webui` (LUKS) or RAM, see README "Data classes and where they live".
