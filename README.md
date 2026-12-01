# Tatami

[![CI](https://github.com/a-trigueros/tatami/actions/workflows/ci.yml/badge.svg)](https://github.com/a-trigueros/tatami/actions/workflows/ci.yml)

[Worktrunk](https://github.com/max-sixty/worktrunk) pour
[jujutsu](https://jj-vcs.dev) : un wrapper de haut niveau autour de `jj` pour
gérer des **workspaces** — création, navigation, intégration, nettoyage — avec
hooks, aliases, approbations et intégration shell.

```text
tt switch feature          # cd dans le workspace `feature` (le wrapper fait le cd)
tt switch -c login         # -c = --create : crée le workspace + bookmark homonyme, puis cd
tt ls                      # = tt list : tableau des workspaces (statuts jj)
tt merge                   # intègre le workspace courant dans main (rebase + ff)
tt remove login            # oublie + met à la poubelle + supprime le bookmark homonyme
                           # (--keep-bookmark pour le conserver)
```

Raccourcis : `tt ls` = `list`, `tt sw` = `switch`, `tt mg` = `merge`,
`tt rb` = `rebase`, `tt rm` = `remove` — visibles dans `--help`. Un alias
config homonyme perd toujours : la vraie sous-commande gagne.

## Installation

Prérequis : [jj](https://jj-vcs.dev) et une toolchain Rust récente. Les
contrats jj sont épinglés empiriquement sur **0.47.1** (voir `PLAN.md`) —
revalider avant toute montée de version de jj.

```text
cargo install --locked --git https://github.com/a-trigueros/tatami
# ou, depuis un clone :
cargo install --path .
```

Un **binaire Windows expérimental** (`x86_64-pc-windows-msvc`) est publié en
release GitHub : le binaire fonctionne (la suite d'intégration tourne sous
Windows en CI) mais il n'y a pas d'intégration shell — `tt switch` imprime la
destination, le `cd` est manuel ; hooks et aliases requièrent `sh` (Git Bash).

## Intégration shell

tatami n'écrit jamais dans vos rc : il **imprime** le bloc à coller.

```text
tatami config shell init          # imprime le bloc (zsh ou bash, détecté via $SHELL)
tatami config shell init zsh      # shell explicite (zsh ou bash)
```

Ajoutez le bloc affiché à votre rc — ou une seule ligne :

```text
eval "$(tatami config shell init zsh)"
```

Le wrapper `tt` intercepte `switch`/`sw` et `merge`/`mg` (les deux impriment le
chemin de destination ; le wrapper fait le `cd`) et passe tout le reste au
binaire. Sans wrapper, `tt switch` imprime le chemin sans déplacer personne. En
zsh, placez le bloc après `compinit` pour que les complétions s'enregistrent.
Un bloc collé avant cette version n'intercepte pas encore `sw`/`mg` :
réimprimez-le (`tatami config shell init`) et remplacez l'ancien entre ses
marqueurs.

Complétion **dynamique** : `switch`/`remove` (et `sw`/`rm`) complètent les noms
de workspaces, `merge`/`rebase` (et `mg`/`rb`) les bookmarks — les scripts
appellent la commande cachée `tatami __complete <cible>` à chaque tabulation
(workspaces pour `remove` excluant le courant). Enregistrée pour `tatami` **et**
le wrapper `tt`.

Sur macOS, `zsh -i -c` ne source pas `~/.zshrc` : tester dans un terminal
interactif, pas via `-c`.

## Configuration

`~/.config/tatami/config.toml`, sinon **fallback** sur
`~/.config/worktrunk/config.toml` — même schéma que worktrunk :

```toml
workspace-path = ".wt/{{ workspace | sanitize }}"
workspace-colocate = true            # nouveaux workspaces avec un worktree git (voir ci-dessous)
trash-retention = "7d"               # purge automatique de la poubelle (voir ci-dessous)

[post-start]
server = "npm run dev"

[aliases]
note = "jj describe -m '{{ args }}'"

[projects."github.com/owner/repo"]
pre-start = "cp .env.example .env"   # soumis à approbation
```

- variables — `workspace-path` : `workspace`, `branch`, `repo` (nom du
  répertoire du dépôt), rendues en **mode strict** : une variable inconnue
  (ex. `owner` du schéma worktrunk) est une **erreur**, jamais
  silencieusement vide ; hooks et aliases : `workspace`, `workspace_path`,
  `repo_path`, `cwd`, `args` (rendu souple) ; filtres : `sanitize` (seuls `/` et `\`
  → `-`), `sanitize_db`, `codename` ;
- `workspace-colocate` — les nouveaux workspaces sont-ils **colocalisés** avec un
  worktree git (un `.git` à leur racine), pour que les outils qui lisent des
  branches git (ex. code-review-graph) voient les bookmarks jj
  ([#7](https://github.com/a-trigueros/tatami/issues/7)) : `true` force,
  `false` interdit, absent → **jj décide** (il colocalise quand le workspace
  courant l'est lui-même). La clé se met dans la config user **et/ou** dans
  `.config/tatami.toml` (le dépôt peut l'exiger de tous) ; priorité
  **flag > config projet > config user > jj**, le flag étant
  `tt switch -c <nom> --colocate` ou `--no-colocate`. Un workspace forcé
  depuis un hôte non colocalisé reçoit son worktree *et* l'export de ses
  bookmarks dès la création. Workspace déjà existant : `jj git colocation
  enable` depuis celui-ci (tatami n'ajoute pas de commande dédiée) ;
- `tt list` marque `colocated` dans la colonne des statuts ;
- `--format json` sur `tt list` pour le machine-readable (`"colocated": true|false`
  par workspace) ;
- hooks projet (`[[pre-start]]`…) soumis à **approbation** au premier run
  (`tt config approvals add` pour les pré-approuver, `--yes` pour contourner
  une invocation) ;
  ⚠️ les hooks s'exécutent via `sh -c` : **quoter les variables contenant des
  chemins** (`cp '{{ workspace_path }}/.env' .env`), sinon `sh` mange les
  backslashes des chemins Windows ;
- `[step.copy-ignored]` : `tt step copy-ignored` copie les fichiers
  git-ignorés du workspace primaire vers le courant (`.worktreeinclude`
  filtre, `--force` écrase) ;
- `trash-retention` — durée de conservation d'un workspace à la poubelle
  après `tt remove` ([#6](https://github.com/a-trigueros/tatami/issues/6)) :
  `"7d"`, `"12h"`… (`tt config show` affiche la valeur effective). Chaque
  commande lancée depuis un workspace **balaye d'abord la poubelle** de son
  dépôt et purge les entrées atteintes — une ligne `trash: purged …` sur
  stderr par entrée, jamais sur stdout (le wrapper shell le consomme).
  `"0d"` = purge à la commande suivante. Absent → **gardé pour toujours** :
  la purge est opt-in, la poubelle peut contenir des fichiers ignorés uniques.
  Une valeur invalide fait échouer le chargement de la config ; une entrée
  dont le nom ne porte pas de timestamp n'est jamais purgée ; un échec de
  purge est un warning, pas un échec de la commande. La complétion
  (`__complete`) et `tt config shell` ne balayent pas.

## État interne

`.jj/tatami/` dans le workspace hôte du stockage partagé (voir `PLAN.md`) :
workspace précédent (`tt switch -`), poubelle (`tt config state clear
--force` pour vider, `trash-retention` pour la purge automatique), logs des
hooks détachés (`logs/`), approbations dans `~/.config/tatami/approvals.toml`.

## Développement

```text
cargo test            # tier rapide + preuves sur vrai jj (le binaire doit être installé)
cargo clippy --all-targets
```

CI : fmt, clippy, tests complets avec vrai `jj` (Linux), tier rapide (macOS).
La version jj de référence est verrouillée dans `.github/workflows/ci.yml`.
Un tag `v*` déclenche la construction d'archives multi-plateformes
(linux-musl x86_64, macOS arm64/x86_64) publiées en release GitHub
(`.github/workflows/release.yml`).

`PLAN.md` documente les décisions, les contrats jj épinglés empiriquement et
l'avancement.

## Licence

[MIT](LICENSE).
