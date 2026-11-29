# rscoop-cli

*Ler em [inglês](README.md).*

O [Scoop](https://scoop.sh), mais rápido. Trabalha sobre a mesma instalação do Scoop: o rscoop-cli
faz ele próprio todos os comandos do Scoop menos o `create`, o `virustotal` e o `shim alter`, que entrega ao Scoop,
por isso pode usar-se em vez do `scoop`. **Quais os comandos que o Scoop faz é escolha de cada um**: a
definição `rscoop_use_scoop` (`sco config rscoop_use_scoop install,uninstall`) lista os que vão para o Scoop, e
`RSCOOP_NATIVE=0` manda-lhe todos os que instalam ou removem aplicações. O plano do resto está em
[docs/rscoop.pt.md](../../docs/rscoop.pt.md).

Sem comando faz o que já fazia: **valida a instalação**. Um só executável de 3,5 MB; textos em
inglês, português e espanhol.

## Comandos

```bat
rscoop-cli list
rscoop-cli search ripgrep
rscoop-cli update
rscoop-cli status
rscoop-cli install ripgrep
```

| Comando | O que faz |
|---|---|
| `list [query]`, `search [query]` | As aplicações instaladas; as dos buckets locais (pelo nome e pelo programa). |
| `info <app> [-v]`, `cat <app>`, `home <app>` | O que se sabe de uma aplicação, o manifesto, a página. |
| `status [--local]` | Se o Scoop e os buckets estão atrasados (consultados ao mesmo tempo) e depois as aplicações desatualizadas, estragadas, descontinuadas e removidas. `--local` não usa a rede. |
| `which`, `prefix`, `depends` | O programa de um comando, a pasta de uma aplicação, o que ela precisa. |
| `export [-c]`, `checkup [full [opções]]` | A instalação em JSON; o `checkup` escreve o que o `scoop checkup` escreve, e o `checkup full` faz depois também as verificações abaixo (valem as opções delas). |
| `update` | Sem nomes de aplicações: atualiza o Scoop e os buckets, estes ao mesmo tempo. |
| `bucket list\|known\|add\|add-fast\|rm`, `config [nome [valor]]`, `alias add\|rm\|list` | Buckets, definições e aliases. O `bucket add-fast <nome> [repo]` (só do rscoop-cli) clona só o último commit: o `extras` em 8,5 s em vez de 33 s, o `versions` em 4,3 s em vez de 21 s; o histórico vem na primeira vez que um `app@versão` desse bucket precisar dele, e o bucket passa então a ser um clone como o do Scoop. Até lá o `app@versão` do próprio Scoop não encontra lá versões antigas (recorre ao `autoupdate`). |
| `download <app…> [-f] [-s] [-a arq]` | Os ficheiros das aplicações para a cache, com as somas conferidas (aria2 quando o Scoop o usaria). |
| `cache show\|rm`, `cleanup <app…>\|* [-g] [-k]` | O que fica guardado: descargas e versões antigas. |
| `hold`, `unhold` | Fixar a versão de aplicações (ou do próprio `scoop`). |
| `shim add\|rm\|list\|info [-g]` | Shims como o Scoop os faz (`.exe` e `.shim`, `.cmd`, `.ps1`, `sh`); o de outra aplicação fica de lado e volta. O `shim alter` é do Scoop. |
| `install <app…> [-giksu]`, `update <app…>\|* [-gfiksq]`, `import <scoopfile.json>`, `reset <app…>\|*`, `uninstall <app…> [-g] [-p]` | Instalar, atualizar, importar, repor e remover aplicações; comparados com o Scoop no Windows Sandbox (aplicações do utilizador e globais, `no_junction`, `use_isolated_path`, instaladores). A extração e os scripts dos manifestos correm no código do próprio Scoop; o `app@versão` vem do histórico git do bucket; manifestos de um ficheiro ou endereço ficam com o Scoop. |
| `outdated`, `leaves`, `uses <app>`, `size [app…]`, `bucket unused` | Não há no Scoop: as aplicações atrás do bucket, as de que nada precisa, as que precisam de uma, o espaço de cada uma, buckets de onde não veio nada. |

**Onde é mais cauteloso do que o Scoop:** o `bucket rm` só aceita o nome de um bucket (`bucket rm ..`
apagaria a instalação); o `cleanup` não remove nada quando não sabe qual é a versão atual, e nunca
segue uma ligação para dentro do `persist`. **O que deixa para o Scoop:** uma atualização que
reporia o repositório do próprio Scoop (outro repositório ou ramo, sem git), ligar a cache SQLite,
manifestos de um ficheiro ou de um endereço da web e descargas por proxy, FTP ou FossHub. A ajuda de cada comando
(`sco install -h`, `sco help install`) é a do Scoop, lida pelo rscoop-cli do script do comando, como o Scoop a lê.

**A cache SQLite do Scoop** (`use_sqlite_cache`): o `scoop.db` é mantido como o Scoop o mantém (`update`,
`bucket add|rm`), e o `search` procura então nele como o Scoop (uma parte do nome, de um programa ou de um atalho, não
uma expressão regular); o `app@versão` procura lá primeiro.

**Cores:** `sco config rscoop_color_output true` pinta as tabelas (nomes, versões, o que está fixado ou falhou), as
mensagens, a ajuda e o relatório das verificações, só num terminal (nunca com `--json` nem `NO_COLOR`). Os números e tamanhos ficam alinhados à direita.

`--json` dá os dados de todos os comandos feitos aqui, `--root CAMINHO` escolhe a instalação e
`--lang en|pt|es` a língua. A instalação é a que o Scoop usaria: `--root`, `SCOOP`, `root_path`, a
pasta do `scoop` que está no `PATH` e por fim `~\scoop`; um `config.json` portátil na raiz conta. O
`compare.ps1` compara as respostas com as do Scoop oficial.

O `search` e o `list` guardam um índice em `%LOCALAPPDATA%\rscoop\index.db` (SQLite) do que leram de cada
manifesto e dos dados de instalação de cada aplicação, pelo tamanho e pela data do ficheiro: só se volta a ler o
que mudou (`search` em 5 000 manifestos: 0,8 → 0,15 s). `RSCOOP_INDEX=0` desliga-o.

### Tempos

Medidos a 2026-11-29 com a 0.3.6 contra o Scoop oficial 0.6.0, em ms (mediana de três depois de uma de aquecimento).
Colunas 2–4: as definições por omissão; 5–7: as definições de desempenho do Scoop (`aria2-enabled` com 16 ligações e
`aria2-min-split-size 2M`, `use_sqlite_cache`, `use_external_7zip`, `use_lessmsi`, `use_git_history false`). Cores:
`rscoop_color_output` ligado e a saída a cores.

**Comandos que só leem**, numa instalação com 367 aplicações e 5 010 manifestos, numa sessão do pwsh 7 (`scoop` é o
`scoop.ps1` na sessão, o `sco` passa pelo shim do Scoop; as definições de uma cópia do `config.json`):

| Comando | Scoop | sco | sco, cores | Scoop, tweaks | sco, tweaks | sco, cores, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 11 033 | 358 | 398 | 10 013 | 286 | 289 |
| `list git` | 381 | 232 | 237 | 315 | 227 | 229 |
| `search ripgrep` | 2 414 | 191 | 193 | 324 | 178 | 180 |
| `search python` | 2 240 | 195 | 222 | 326 | 181 | 199 |
| `info git` | 943 | 514 | 517 | 917 | 506 | 505 |
| `cat git` | 338 | 121 | 120 | 310 | 119 | 123 |
| `status --local` | 26 737 | 628 | 626 | 26 612 | 626 | 628 |
| `status` | 29 804 | 2 584 | 2 610 | 29 838 | 2 571 | 2 565 |
| `which git` | 235 | 134 | 130 | 228 | 135 | 130 |
| `prefix git` | 204 | 117 | 123 | 200 | 118 | 117 |
| `depends git` | 366 | 122 | 124 | 396 | 122 | 120 |
| `bucket list` | 2 287 | 454 | 463 | 2 311 | 459 | 450 |
| `bucket known` | 199 | 119 | 118 | 222 | 116 | 119 |
| `cache show` | 254 | 120 | 120 | 226 | 122 | 121 |
| `config` | 201 | 116 | 117 | 189 | 121 | 115 |
| `config aria2-enabled` | 196 | 115 | 116 | 194 | 118 | 116 |
| `export` | 13 336 | 639 | 606 | 13 430 | 625 | 612 |
| `shim list` | 41 362 | 1 145 | 1 171 | 41 809 | 1 206 | 1 171 |
| `shim info git` | 275 | 213 | 217 | 277 | 216 | 219 |
| `alias list` | 204 | 116 | 117 | 205 | 116 | 121 |
| `checkup` | 235 | 117 | 124 | 232 | 119 | 119 |
| `help` | 438 | 117 | 115 | 459 | 116 | 137 |
| `help install` | 260 | 117 | 121 | 281 | 118 | 119 |
| `install -h` | 268 | 116 | 116 | 261 | 119 | 118 |
| `outdated` | — | 638 | 610 | — | 611 | 694 |
| `leaves` | — | 475 | 483 | — | 474 | 466 |
| `uses 7zip` | — | 386 | 383 | — | 356 | 356 |
| `size git` | — | 544 | 569 | — | 555 | 545 |
| `bucket unused` | — | 314 | 317 | — | 315 | 314 |
| `scoop which git` (entregue ao Scoop) ² | 218 | 1 138 | 1 161 | 219 | 1 139 | 1 156 |
| `checkup full` (1.ª vez: 12 777) | — | 6 398 | 6 396 | — | — | — |

Os comandos que só o rscoop-cli tem não têm coluna do Scoop. ² Entregue ao Scoop (o `sco scoop …` entrega sempre): o
tempo do Scoop mais o arranque do pwsh e do Scoop (~0,9 s); o sco não lê nem muda o que o Scoop escreve, por isso as
cores aí não mudam nada. O `checkup full` é só do rscoop-cli: a primeira vez lê tudo, as seguintes usam a cache dele.
Porque alguns demoram mais: o `status` pergunta ao remoto de cada bucket (`git fetch`, cerca de 1 s cada no GitHub;
todos ao mesmo tempo no sco, um depois do outro no Scoop); o `outdated`, o `leaves` e o `uses` leem os dados de
instalação de todas as aplicações (aqui 367); o `size` soma todos os ficheiros da aplicação, dos dados persistentes e
dos descarregamentos.

**Comandos que escrevem**, no Windows Sandbox (um novo para cada coluna; os descarregamentos da cache, o `bucket add`
é um `git clone`; os cenários `bench` e `benchtuned` do `sandbox/sandbox.ps1`). A instalação ficou igual à do Scoop
depois de cada passo:

| Comando | Scoop | sco | sco, cores | Scoop, tweaks | sco, tweaks | sco, cores, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `install` (9 aplicações) | 7 256 | 8 857 | 8 544 | 6 725 | 8 109 | 8 088 |
| `update <4 aplicações> --force` | 2 912 | 4 126 | 4 344 | 2 596 | 4 164 | 4 107 |
| `reset *` | 2 325 | 379 | 283 | 2 607 | 289 | 307 |
| `uninstall` (3 aplicações com scripts) | 746 | 3 056 | 3 419 | 704 | 3 087 | 3 101 |
| `uninstall ditto --purge` | 188 | 111 | 128 | 161 | 114 | 114 |
| `import` (9 aplicações) | 18 279 | 20 476 | 16 468 | 15 090 | 18 160 | 18 520 |
| `install fzf@0.74.3` ¹ | 1 385 | 4 172 | 4 537 | 2 281 | 7 011 | 6 737 |
| `hold jq` | 45 | 26 | 29 | 65 | 22 | 29 |
| `unhold jq` | 47 | 22 | 24 | 63 | 27 | 29 |
| `config <nome> <valor>` | 36 | 28 | 22 | 44 | 23 | 24 |
| `config rm <nome>` | 37 | 23 | 23 | 48 | 27 | 22 |
| `alias add` | 47 | 24 | 22 | 60 | 47 | 26 |
| `alias rm` | 38 | 20 | 26 | 60 | 26 | 25 |
| `shim add` | 52 | 25 | 23 | 67 | 25 | 31 |
| `shim rm` | 41 | 22 | 29 | 52 | 25 | 24 |
| `download jq` (na cache) | 75 | 55 | 41 | 172 | 35 | 36 |
| `cache rm jq` | 65 | 26 | 25 | 119 | 27 | 24 |
| `cleanup *` | 98 | 25 | 31 | 149 | 29 | 30 |
| `bucket add versions` | 14 615 | 14 505 | 14 627 | 16 513 | 14 566 | 14 392 |
| `bucket rm versions` | 234 | 202 | 266 | 244 | 310 | 256 |
| `update` (buckets) | 4 046 | 946 | 906 | 2 060 | 1 062 | 1 028 |

¹ Com `use_git_history false` (os tweaks), o `app@versão` é entregue ao Scoop (o `autoupdate` dele).

O que resta no `install`, no `update` e no `uninstall` é o arranque de um PowerShell para a extração e os scripts, que
correm no código do próprio Scoop (cerca de 1 s num PC, 3 s no Windows Sandbox); o Scoop, já a correr numa sessão, não
o paga. O `bucket add` é, nos dois, o `git clone` do bucket (o histórico todo, de que o `app@versão` precisa).

**Extração.** O que o Scoop dá ao 7-Zip (`.zip` com o 7-Zip instalado, `.7z`, `.tar.*`, `.gz`, `.xz`, `.zst`, `.iso`…) é extraído pelo próprio rscoop-cli, com o mesmo `7z.exe` e os mesmos argumentos; os scripts de uma manifesta só correm quando ela os tem. Uma aplicação sem scripts instala-se sem nenhum PowerShell (`install fzf@0.74.3` no Windows Sandbox: 1,2 s, o Scoop 2,2 s).

**O que o sco entrega ao Scoop.** Sempre: `create`, `virustotal`, `shim alter`, `uninstall scoop`, um comando que o sco
não conhece e `sco scoop <comando>`. No `install`: manifestos de um ficheiro ou de um endereço, `proxy`,
`show_manifest`, reparar uma instalação que falhou, descarregamentos que só o Scoop faz (FTP, FossHub) e, com
`use_git_history false`, o `app@versão`. No `update`: um Scoop que não é repositório git, ou outro repositório ou
ramo. Ligar o `use_sqlite_cache`. E todos os comandos nomeados no `rscoop_use_scoop` (`sco config rscoop_use_scoop
install,uninstall`). O que custa entregar, no Windows Sandbox com o `rscoop_use_scoop` em
`install,update,uninstall,import,reset` (cenário `benchscoop`; a coluna do Scoop é a do `bench`):

| Comando | Scoop | sco, entregue ao Scoop |
|---|---:|---:|
| `install` (9 aplicações) | 7 256 | 12 764 |
| `update <4 aplicações> --force` | 2 912 | 6 658 |
| `reset *` | 2 325 | 6 044 |
| `uninstall` (3 aplicações com scripts) | 746 | 3 637 |
| `uninstall ditto --purge` | 188 | 4 348 |
| `import` (9 aplicações) | 18 279 | 20 408 |
| `install fzf@0.74.3` | 1 385 | 5 239 |
| `update` (buckets) | 4 046 | 6 074 |

Cada comando entregue arranca um PowerShell novo e o Scoop nele (3 a 4 s no Windows Sandbox, cerca de 1 s num PC), o
que o `scoop` escrito numa sessão não faz. Mais em [docs/rscoop.pt.md](../../docs/rscoop.pt.md) §20–23.

## Verificar uma instalação

Sem comando, o rscoop-cli valida uma instalação do Scoop, esteja onde estiver, e indica o que está
estragado ou ainda aponta para uma raiz antiga do Scoop — por exemplo depois de mudar o Scoop de
`D:\Portable\scoop` para `E:\Portable\scoop`. Por omissão **não altera nada**: só lê ficheiros e o
registo. Com `--fix` corrige o que conseguir (ver [Correções](#correções)).

É a versão em Rust do `scoop-check` em Python, com as mesmas verificações, opções e
relatório, e duas utilizações do SQLite para ser mais rápido (ver [Rapidez](#rapidez)).

## Como correr

```bat
rscoop-cli
rscoop-cli --lang pt --skip configs
rscoop-cli --json > relatorio.json
```

O código de saída é 0 quando não se encontra nada, 1 quando há erros ou avisos (ou, com
`--fix`, quando uma correção falhou) e 2 para opções erradas.

### Opções

| Opção | O que faz |
|---|---|
| `--root CAMINHO` | Raiz do Scoop a verificar. Por omissão: a variável `SCOOP` (processo, utilizador, sistema), depois `root_path` em `~\.config\scoop\config.json`, depois `~\scoop`. |
| `--old-root CAMINHO` | Uma raiz anterior a procurar (pode repetir-se). Sem ela, as outras raízes são encontradas na mesma pelos caminhos com a forma `X:\…\scoop\apps\…` (ou `shims`, `persist`, `buckets`, `cache`, `modules`). |
| `--json` | Relatório em JSON em vez de texto. |
| `--checks LISTA` / `--skip LISTA` | Fazer só, ou saltar, algumas verificações (identificadores abaixo, separados por vírgulas). |
| `--max N` | Problemas mostrados por verificação no relatório de texto (predefinição 50, `0` = todos). O JSON tem sempre todos. |
| `--config-depth N` | Profundidade das pastas onde se procuram ficheiros de configuração em `apps\*\current` (predefinição 3). |
| `--persist-depth N` | Profundidade das pastas onde se procuram ficheiros de configuração em `persist` (predefinição 5). |
| `--lang en\|pt\|es` | Língua do relatório (predefinição: `RSCOOP_LANG`, depois a língua do Windows; inglês para as outras). |
| `--fix [LISTA]` | Corrige o que for possível; opcionalmente só algumas verificações (`current`, `persist`, `shims`, `regfiles`, `configs`, `shortcuts`, `registry`, `env`). |
| `--dry-run` | Mostra as correções que o `--fix` faria, sem alterar nada. |
| `--backup-dir CAMINHO` | Onde o `--fix` guarda as cópias de segurança (predefinição `%LOCALAPPDATA%\rscoop\backup\<data-hora>`). |
| `--no-cache` | Volta a ler todos os ficheiros e não mexe na cache. |
| `-q`, `--quiet` | Sem linhas de progresso no stderr. |

## Verificações

| Id | O que se verifica |
|---|---|
| `roots` | De onde vem a raiz; se `SCOOP` e `SCOOP_GLOBAL` (processo, utilizador, sistema) e `root_path`/`global_path` do `config.json` apontam para pastas que existem; se `SCOOP` e `root_path` coincidem. |
| `shims` | Cada `<raiz>\shims\*.shim`, `*.cmd`, `*.ps1` e shim bash sem extensão: o destino existe e não está noutra raiz; os `.exe` e `.shim` andam aos pares. Os shims alternativos (`x.shim.app`) dão avisos. |
| `current` | `apps\<app>\current` é uma junção para uma pasta de versão que existe. Uma **pasta `current` vazia** (o que uma cópia simples da árvore deixa em vez da junção) é um erro, com a pasta de versão para onde devia apontar. |
| `persist` | Para cada entrada `persist` do manifesto instalado: a pasta é uma junção (ou o ficheiro uma ligação física) para `<raiz>\persist\<app>\…`. |
| `install` | Aplicações sem `scoop-install.json`/`scoop-manifest.json` (ou os antigos `install.json`/`manifest.json`) — o "Install failed" do `scoop list`; manifestos que já não estão no bucket; buckets que faltam ou não são repositórios git. |
| `shortcuts` | Ficheiros `.lnk` nas pastas `Scoop Apps` do menu Iniciar (do utilizador e de todos): destino, pasta de trabalho e ícone. |
| `regfiles` | Ficheiros `.reg` em `apps\*\current` (como o `install-context.reg`), que têm caminhos absolutos escritos na instalação. |
| `registry` | `Software\Classes`, `Run`, `RunOnce`, `App Paths` e `Uninstall` em HKCU: valores que apontam para dentro de outra raiz do Scoop ou para ficheiros que não existem (em `Classes` e `Uninstall` só contam os ficheiros em falta dentro da raiz do Scoop). |
| `env` | Variáveis do utilizador e do sistema (lidas do registo): cada entrada do `PATH` e cada variável com ar de caminho existe e não está noutra raiz; a pasta dos shims está no `PATH`. |
| `configs` | Ficheiros de configuração de texto (`.ini`, `.json`, `.cfg`, `.conf`, `.xml`, `.toml`, `.yaml`, `gitconfig`, …, até 512 KB) em `apps\*\current` e `persist` com um caminho dentro de outra raiz ou um caminho em falta dentro da atual. |

A raiz global (`SCOOP_GLOBAL`, `global_path` ou `%ProgramData%\scoop`) também conta como
raiz atual; as suas aplicações, shims e pasta persist também são verificados quando existe.

## Rapidez

Na primeira corrida quase todo o tempo vai para abrir uns 30 000 ficheiros pequenos — e o
antivírus lê cada um na primeira abertura. O rscoop-cli guarda uma cache em
`%LOCALAPPDATA%\rscoop\cache.db` (SQLite): para cada shim, atalho, JSON de instalação ou
manifesto, `.reg` e ficheiro de configuração, o tamanho, a data de modificação e o que se
leu dele (nos ficheiros de configuração, só os caminhos encontrados). Um ficheiro com o
mesmo tamanho e a mesma data não volta a ser aberto; se os caminhos existem verifica-se
sempre de novo. As linhas sem uso há 30 dias são apagadas. `--no-cache` desliga-a.

Com o `use_sqlite_cache` do Scoop ligado, a verificação `install` lê também o `scoop.db`
do próprio Scoop (os manifestos de todos os buckets) numa só consulta; uma aplicação que
lá não esteja é procurada na pasta do bucket, porque essa base de dados pode estar
atrasada.

Na instalação para que foi escrito (1500 aplicações, 28 000 ficheiros de configuração,
disco rígido):

| | Primeira corrida | Seguintes |
|---|---|---|
| `scoop-check` em Python | 264 s | 264 s |
| rscoop-cli | 261 s | 17 s |

Os ficheiros de configuração são lidos em várias threads. A primeira corrida depende do
disco e do antivírus, como a versão em Python.

## Correções

```bat
rscoop-cli --fix --dry-run
rscoop-cli --fix
```

Corra primeiro com `--dry-run` para ver a lista. Depois o `--fix` corrige, por esta ordem:

| Verificação | Correção |
|---|---|
| `current` | Uma pasta `current` vazia ou uma junção estragada passa a ser uma junção para a pasta da versão mais recente. |
| `persist` | Um item persistente em falta ou mal ligado passa a ser uma junção (pasta) ou ligação física (ficheiro) para `<raiz>\persist\<app>\…`, quando esse existe. Ficheiros ou pastas normais no caminho ficam como estão. |
| `shims`, `regfiles`, `configs` | A raiz antiga é substituída pela atual no texto, em todas as grafias (`\`, `/` e o `\\` dos ficheiros JSON e `.reg`); a codificação (UTF-8, UTF-16, BOM, Windows-1252) e o atributo só de leitura mantêm-se. |
| `shortcuts` | O atalho é recriado através do `WScript.Shell`, com a raiz antiga substituída no destino, argumentos, pasta de trabalho e ícone. (Mudar só o destino deixa o caminho antigo dentro do ficheiro, na secção LinkInfo — é o que o `scoop reset` faz.) Atalhos que o WScript não consegue ler ficam como estão. |
| `registry`, `env` | Valores de HKCU e variáveis do utilizador/sistema: a raiz antiga é substituída, mantendo o tipo do valor. As variáveis do sistema precisam de uma linha de comandos de administrador. Os programas abertos são avisados de que o ambiente mudou. |

Cada ficheiro alterado é primeiro copiado para a pasta de cópias de segurança (dentro de
uma pasta com o nome do disco), e os valores do registo alterados ficam em `registry.json`,
com o valor antigo e o novo. Ficheiros em falta que não estão noutra raiz não se podem
corrigir automaticamente e continuam no relatório. Volte a correr o rscoop-cli no fim para ver
o que falta.

## Testes

```powershell
./dev.ps1 test -p rscoop-cli
```

Os testes criam uma árvore Scoop falsa (junções, ligações físicas, shims, atalhos,
ficheiros `.reg` e de configuração) em `target\rscoop-tests` e usam um registo em memória;
o registo verdadeiro nunca é lido nem alterado.

## Línguas

Os textos estão em `src/strings.txt`: uma linha por chave com os textos em inglês,
português europeu e espanhol, separados por tabulações.

## Linux

O Scoop só existe no Windows: em Linux o rscoop-cli só diz isso.
