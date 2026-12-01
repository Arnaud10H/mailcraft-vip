# MailCraft VIP — consignes propres au fork Artisan Digital

Complète le `CLAUDE.md` de la racine (celui de l'amont, à ne pas modifier ici : il change à chaque synchro).
Ce fichier est suivi par git malgré `/.claude/` dans `.gitignore` (`git add -f`).

## Dépôt et branches
- Vérité : Forgejo `ssh://git@ikoula:2223/arnaud/mailcraft-vip.git` (remote `forgejo`). `upstream` = UCS-Care-Group/mailcraft ; `origin` (billsecond) figé.
- `vip-ucs` = branche intégrée, jamais réécrite. La synchro amont nocturne y fusionne `upstream/main` (04:47, `packaging/vip-sync-upstream.sh`, `docs/vip-maintenance.md`).
- Un seul dépôt : `~/Code/mailcraft-vip` reste sur `vip-ucs`, `~/Code/mailcraft-vip-sync` appartient à la synchro (ne pas y travailler).
- Chaque évolution : `git -C ~/Code/mailcraft-vip worktree add ../mailcraft-vip.wt/<sujet> -b claude/<sujet> forgejo/vip-ucs`, commits `VIPnn: …`. Push et fusion dans `vip-ucs` seulement sur accord d'Arnaud. Worktree fini : `git worktree move` vers `~/Code/_a_supprimer/`, jamais d'effacement.
- Les points d'accroche VIP à préserver lors des fusions amont : `docs/vip-maintenance.md`.

## Construire, tester, essayer
- `cargo build --release -p mailcraft -p mailcraft-cli`
- Tests ciblés : `cargo test -p mailcraft-engine vip`, `cargo test -p mailcraft-model vip` ; complet : `cargo xtask ci` (besoin des paquets `rust-wasm` et `cargo-deny`).
- Essai sans toucher la Prod (7991) ni la Nightly (7992) :
  `XDG_CONFIG_HOME=~/.config/mailcraft-dev cargo run --release -p mailcraft -- --sample --control 7993`
- Ne jamais fermer ni relancer la Prod d'Arnaud sans le prévenir : d'autres sessions s'en servent par MCP.

## Livraison (canaux)
Scripts hors dépôt : `~/Nextcloud/Claude/scripts/infra/mailcraft-channels/`.
1. Fusion de `claude/<sujet>` dans `vip-ucs` et push Forgejo (accord d'Arnaud).
2. Nightly : `mailcraft-nightly.timer` (06:30) compile `forgejo/vip-ucs` et publie ; à la main : `nightly-build.zsh`. Installation : `install-mailcraft.sh nightly`.
3. Prod : `promote-prod` (copie exacte de la Nightly testée), seulement sur accord d'Arnaud.

## Secrets
Aucun secret dans le dépôt ni dans un fichier : `secret <item>` (Vaultwarden, noms dans `~/Nextcloud/Claude/vault/Secrets.md`). `.env` reste ignoré par git.

## Doc
Fiche projet : `~/Nextcloud/Claude/vault/Projets/MailCraft.md` ; technique : `vault/Projets/Technique/mailcraft-vip.md`.
