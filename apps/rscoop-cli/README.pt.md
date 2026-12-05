# rscoop-cli

*Ler em [inglês](README.md).*

O [Scoop](https://scoop.sh), mais rápido. Trabalha sobre a mesma instalação do Scoop: o rscoop-cli
faz ele próprio todos os comandos do Scoop menos o `create`, o `virustotal` e o `shim alter`, que entrega ao Scoop,
por isso pode usar-se em vez do `scoop`. **Quais os comandos que o Scoop faz é escolha de cada um**: a
definição `rscoop_use_scoop` (`sco config rscoop_use_scoop install,uninstall`) lista os que vão para o Scoop, e
`RSCOOP_NATIVE=0` manda-lhe todos os que instalam ou removem aplicações. O plano do resto está em
[docs/rscoop.pt.md](../../docs/rscoop.pt.md).

Também **valida a instalação** (`checkup full`), que era o que fazia antes de ter comandos. Um só executável de 3,5 MB; textos em
inglês, português e espanhol.

## Comandos

```bat
rscoop-cli list
rscoop-cli search ripgrep
rscoop-cli update
rscoop-cli status
rscoop-cli install ripgrep
```

`sco`, `sco -h` e `sco help` mostram a lista do `scoop help` (os comandos do Scoop da instalação e os seus aliases,
com os resumos) com uma coluna que diz quem corre cada um com as tuas definições (`sco`, `Scoop`, ou `sco` menos uma
parte, como o `shim alter`); depois os comandos que só o rscoop-cli tem, as definições que mudam como as aplicações
são descarregadas e extraídas (aria2, 7-Zip, a cache SQLite, lessmsi) e as do rscoop-cli (o que vai para o Scoop,
`rscoop_stop_on_error`, cores, `RSCOOP_NATIVE`). `sco help <comando>` mostra a ajuda de um comando.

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
| `install <app…> [-giksu]`, `update <app…>\|* [-gfiksqr]`, `import <scoopfile.json>`, `reset <app…>\|*`, `uninstall <app…> [-g] [-p]` | Instalar, atualizar, importar, repor e remover aplicações; comparados com o Scoop no Windows Sandbox (aplicações do utilizador e globais, `no_junction`, `use_isolated_path`, instaladores). A extração e os scripts dos manifestos correm no código do próprio Scoop; o `app@versão` vem do histórico git do bucket; manifestos de um ficheiro ou endereço ficam com o Scoop. |
| `outdated`, `leaves`, `uses <app>`, `size [app…]`, `bucket unused` | Não há no Scoop: as aplicações atrás do bucket, as de que nada precisa, as que precisam de uma, o espaço de cada uma, buckets de onde não veio nada. |
| `repair [app…] [-y\|-k] [-n]` | Não há no Scoop: corrige o que o `status` mostra (ver abaixo). |
| `schedule add\|show\|rm\|run` | Não há no Scoop: manutenção agendada (ver abaixo). |

**Onde é mais cauteloso do que o Scoop:** o `bucket rm` só aceita o nome de um bucket (`bucket rm ..`
apagaria a instalação); o `cleanup` não remove nada quando não sabe qual é a versão atual, e nunca
segue uma ligação para dentro do `persist`. **O que deixa para o Scoop:** uma atualização que
reporia o repositório do próprio Scoop (outro repositório ou ramo, sem git), ligar a cache SQLite,
manifestos de um ficheiro ou de um endereço da web e descargas por proxy, FTP ou FossHub. A ajuda de cada comando
(`sco install -h`, `sco help install`) é a do Scoop, lida pelo rscoop-cli do script do comando, como o Scoop a lê.

**Quando uma aplicação falha:** num `install`, `update`, `uninstall` ou `import` de várias aplicações, o Scoop pára
na primeira que falha (um hash errado, por exemplo) e as seguintes ficam por fazer; num `update *` a que falhou passa a
ser a primeira, e o comando falha logo outra vez. O rscoop-cli continua com as outras, salta as que precisam da que
falhou e diz no fim quais ficaram por fazer (código de saída 1). `sco config rscoop_stop_on_error true` repõe o
comportamento do Scoop.

**Reparar o que o `status` mostra:** o `sco repair` atualiza primeiro os buckets (uma soma errada costuma corrigir-se
lá), mostra o que vai fazer (`-n` fica por aí) e depois, em cada aplicação (ou só nas indicadas):

| O `status` mostra | O `repair` faz |
|---|---|
| `Install failed` com uma versão ainda lá | `reset` (o que o `install` do Scoop faz primeiro); se não chegar, como abaixo. |
| `Install failed` (também com `Manifest removed`: sem dados da instalação) | `uninstall` (os dados persistentes ficam) e `install` do bucket de onde veio (senão do bucket que a tem agora), até 3 vezes. Se continuar a falhar: se a aplicação já não está lá, diz-o e como a instalar mais tarde; se a pasta fica estragada, pergunta se a remove (`-y` remove, `-k` mantém; sem consola para perguntar, mantém). |
| `Missing Dependencies` | O `install` delas. |
| Uma versão mais nova (não retida) | `update`, uma vez; um update que deixe a aplicação estragada passa pela reparação acima. Se a aplicação está a correr (um ficheiro em uso), diz para a fechares e correres o `repair` de novo. |
| Só `Held package`, `Deprecated` ou `Manifest removed` | Nada: ficam listadas no fim. |

Cada passo é o comando do rscoop-cli (ou o do Scoop, nos comandos que entregas ao Scoop), por isso mostra o que
mostraria sozinho. No fim: o que foi reparado, removido, deixou de estar instalado, não foi atualizado e continua
estragado (código 1 se ficar alguma coisa). As aplicações globais precisam de administrador. O `--fix` (abaixo) é outra
coisa: caminhos para uma raiz antiga.

**Atualizar aplicações que estão a correr:** o Scoop não atualiza uma aplicação enquanto um programa dela está a correr
(os ficheiros estão em uso), e o rscoop-cli também não. Com `-r`/`--restart` (só do rscoop-cli; o `-f`/`--force` do
Scoop é outra coisa: instalar de novo a mesma versão) fecha-os depois de descarregar a versão nova, atualiza a aplicação
e volta a lançá-los como tinham sido lançados: a mesma linha de comandos, a partir do `current` em vez da pasta da
versão antiga, na mesma pasta de trabalho, como filhos do programa que os lançou (o Explorador, um terminal, …), com o
ambiente do utilizador tal como está agora. Primeiro pede às janelas que fechem. Se 10 s depois um continuar a mostrar
uma janela (está a perguntar alguma coisa, como se é para gravar, ou não fecha enquanto trabalha), nenhum programa da
aplicação é terminado e ela não é atualizada: uma aplicação nunca fica meio fechada. Senão, os que ainda correm são
terminados. Só se lançam de novo os programas com janela que não foram lançados pela própria aplicação; um programa de
consola (de um terminal, ou um servidor que outro programa corre) é fechado e não volta a ser lançado, e a saída diz-o.

```powershell
sco update * --restart
```
**Manutenção agendada:** `sco schedule add` cria uma tarefa tua no Agendador de Tarefas do Windows (sem
administrador), que corre sem janela e deixa um registo em `%LOCALAPPDATA%\rscoop\schedule` (os 20 últimos):

```powershell
sco schedule add                                   # todos os dias às 01:00: update (com --restart), cleanup, backup
sco schedule add --tasks update,cleanup --every weekly --day domingo --at 13:30 --no-restart
sco schedule add --every monthly --day 1 --tasks update,repair,backup,checkup
sco schedule show                                  # quando, que passos, próxima e última execução, resultado
sco schedule run                                   # os passos agora, nesta consola
sco schedule rm
```

Os passos: `update` (o Scoop, os buckets e `update * --restart`, que continua depois de uma aplicação que falhe;
sem `--restart` com `--no-restart`), `repair`
(`repair -k`, logo a seguir ao update: o que o `status` ainda mostra; sem ninguém a quem perguntar, uma pasta
estragada fica, mas uma instalação falhada que não se consegue instalar de novo fica desinstalada, com os dados
persistentes, como no `repair`; não está nos passos por omissão), `cleanup`
(`cleanup * -k`: versões antigas e descarregamentos desatualizados), `backup` (`export -c` em
`%LOCALAPPDATA%\rscoop\backups\scoopfile-<data>.json`, as 10 últimas; o `import` repõe-nas) e `checkup` (`checkup
full`, com o relatório no registo). Cada passo corre à parte, por isso um que falhe não impede os outros. `--every`:
`daily`, `weekly` (`--day` `sunday`/`domingo`, `mon`/`seg`…) ou `monthly` (`--day 1`–`31`). Se o PC estiver
desligado à hora marcada, corre logo que possa (com rede), e então os programas das aplicações atualizadas fecham e
abrem de novo à tua frente. As aplicações globais ficam de fora (precisam de administrador). Uma tarefa criada por uma
versão anterior fica como estava (semanal, sem `--restart`) até se correr de novo o `sco schedule add`.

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

Medidos a 2026-11-29 com a 0.3.7 contra o Scoop oficial 0.6.0, em ms (mediana de três depois de uma de aquecimento).
Colunas 2–4: as definições por omissão; 5–7: as definições de desempenho do Scoop (`aria2-enabled` com 16 ligações e
`aria2-min-split-size 2M`, `use_sqlite_cache`, `use_external_7zip`, `use_lessmsi`, `use_git_history false`). Cores:
`rscoop_color_output` ligado e a saída a cores.

**Comandos que só leem**, numa instalação com 367 aplicações e 5 010 manifestos, numa sessão do pwsh 7 (`scoop` é o
`scoop.ps1` na sessão, o `sco` passa pelo shim do Scoop; as definições de uma cópia do `config.json`):

| Comando | Scoop | sco | sco, cores | Scoop, tweaks | sco, tweaks | sco, cores, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 13 737 | 398 | 293 | 11 887 | 365 | 366 |
| `list git` | 340 | 230 | 246 | 366 | 281 | 254 |
| `search ripgrep` | 2 362 | 196 | 196 | 359 | 221 | 232 |
| `search python` | 2 449 | 205 | 215 | 363 | 208 | 198 |
| `info git` | 990 | 580 | 550 | 1 079 | 587 | 589 |
| `cat git` | 368 | 128 | 142 | 370 | 147 | 135 |
| `status --local` | 29 019 | 662 | 726 | 30 579 | 713 | 706 |
| `status` | 31 687 | 2 664 | 2 646 | 34 185 | 2 929 | 2 899 |
| `which git` | 248 | 151 | 147 | 258 | 147 | 149 |
| `prefix git` | 220 | 128 | 130 | 226 | 153 | 135 |
| `depends git` | 362 | 130 | 132 | 384 | 144 | 139 |
| `bucket list` | 2 464 | 483 | 495 | 2 668 | 499 | 497 |
| `bucket known` | 223 | 129 | 128 | 260 | 134 | 132 |
| `cache show` | 258 | 138 | 134 | 267 | 143 | 136 |
| `config` | 223 | 125 | 131 | 225 | 130 | 135 |
| `config aria2-enabled` | 208 | 137 | 133 | 226 | 131 | 135 |
| `export` | 14 001 | 654 | 656 | 15 705 | 710 | 709 |
| `shim list` | 49 205 | 1 444 | 1 400 | 47 743 | 1 371 | 1 345 |
| `shim info git` | 317 | 247 | 260 | 317 | 252 | 257 |
| `alias list` | 245 | 132 | 131 | 259 | 130 | 134 |
| `checkup` | 267 | 144 | 134 | 262 | 130 | 136 |
| `help` | 517 | 127 | 132 | 513 | 163 | 129 |
| `help install` | 304 | 142 | 137 | 338 | 130 | 132 |
| `install -h` | 312 | 142 | 131 | 310 | 131 | 137 |
| `outdated` | — | 799 | 711 | — | 709 | 716 |
| `leaves` | — | 592 | 568 | — | 594 | 588 |
| `uses 7zip` | — | 468 | 460 | — | 439 | 430 |
| `size git` | — | 653 | 638 | — | 630 | 645 |
| `bucket unused` | — | 372 | 403 | — | 379 | 378 |
| `scoop which git` (entregue ao Scoop) ² | 259 | 1 292 | 1 314 | 270 | 1 280 | 1 322 |
| `checkup full` (1.ª vez: 16 035) | — | 7 342 | 7 215 | — | — | — |

Os comandos que só o rscoop-cli tem não têm coluna do Scoop. ² Entregue ao Scoop (o `sco scoop …` entrega sempre): o
tempo do Scoop mais o arranque do pwsh e do Scoop (~1 s); o sco não lê nem muda o que o Scoop escreve, por isso as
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
| `install` (9 aplicações) | 8 082 | 9 346 | 7 951 | 7 298 | 8 312 | 8 443 |
| `update <4 aplicações> --force` | 3 193 | 4 221 | 4 090 | 2 794 | 4 082 | 4 235 |
| `reset *` | 2 520 | 337 | 315 | 2 786 | 342 | 373 |
| `uninstall` (3 aplicações com scripts) | 775 | 3 490 | 3 542 | 759 | 3 416 | 3 692 |
| `uninstall ditto --purge` | 216 | 110 | 112 | 186 | 110 | 112 |
| `import` (9 aplicações) | 20 301 | 19 906 | 18 349 | 17 424 | 20 104 | 21 618 |
| `install fzf@0.74.3` ¹ | 1 534 | 1 324 | 1 216 | 2 424 | 9 151 | 9 103 |
| `hold jq` | 70 | 31 | 41 | 59 | 26 | 36 |
| `unhold jq` | 72 | 31 | 30 | 57 | 32 | 29 |
| `config <nome> <valor>` | 149 | 37 | 29 | 42 | 25 | 46 |
| `config rm <nome>` | 42 | 32 | 30 | 41 | 27 | 36 |
| `alias add` | 61 | 29 | 32 | 56 | 31 | 40 |
| `alias rm` | 45 | 32 | 31 | 48 | 27 | 44 |
| `shim add` | 64 | 34 | 33 | 64 | 32 | 38 |
| `shim rm` | 46 | 28 | 65 | 44 | 51 | 34 |
| `download jq` (na cache) | 95 | 47 | 42 | 170 | 45 | 43 |
| `cache rm jq` | 62 | 62 | 34 | 118 | 31 | 39 |
| `cleanup *` | 122 | 34 | 33 | 156 | 34 | 78 |
| `bucket add versions` | 16 367 | 16 379 | 16 152 | 18 569 | 17 063 | 17 185 |
| `bucket rm versions` | 259 | 264 | 253 | 325 | 264 | 265 |
| `update` (buckets) | 4 487 | 967 | 1 204 | 2 380 | 1 270 | 1 193 |

¹ Com `use_git_history false` (os tweaks), o `app@versão` é entregue ao Scoop (o `autoupdate` dele).

O que resta no `install`, no `update` e no `uninstall` é o arranque de um PowerShell para a extração e os scripts, que
correm no código do próprio Scoop (cerca de 1 s num PC, 3 s no Windows Sandbox); o Scoop, já a correr numa sessão, não
o paga. O `bucket add` é, nos dois, o `git clone` do bucket (o histórico todo, de que o `app@versão` precisa).

**Extração.** O que o Scoop dá ao 7-Zip (`.zip` com o 7-Zip instalado, `.7z`, `.tar.*`, `.gz`, `.xz`, `.zst`, `.iso`…) é extraído pelo próprio rscoop-cli, com o mesmo `7z.exe` e os mesmos argumentos; os scripts de uma manifesta só correm quando ela os tem. Uma aplicação sem scripts instala-se sem nenhum PowerShell (`install fzf@0.74.3` no Windows Sandbox: 1,3 s, o Scoop 1,5 s).

**O que o sco entrega ao Scoop.** Sempre: `create`, `virustotal`, `shim alter`, `uninstall scoop`, um comando que o sco
não conhece e `sco scoop <comando>`. No `install`: manifestos de um ficheiro ou de um endereço, `proxy`,
`show_manifest`, reparar uma instalação que falhou, descarregamentos que só o Scoop faz (FTP, FossHub) e, com
`use_git_history false`, o `app@versão`. No `update`: um Scoop que não é repositório git, ou outro repositório ou
ramo. Ligar o `use_sqlite_cache`. E todos os comandos nomeados no `rscoop_use_scoop` (`sco config rscoop_use_scoop
install,uninstall`). O que custa entregar, no Windows Sandbox com o `rscoop_use_scoop` em
`install,update,uninstall,import,reset` (cenário `benchscoop`; a coluna do Scoop é a do `bench`):

| Comando | Scoop | sco, entregue ao Scoop |
|---|---:|---:|
| `install` (9 aplicações) | 8 082 | 12 877 |
| `update <4 aplicações> --force` | 3 193 | 7 209 |
| `reset *` | 2 520 | 6 739 |
| `uninstall` (3 aplicações com scripts) | 775 | 5 285 |
| `uninstall ditto --purge` | 216 | 5 156 |
| `import` (9 aplicações) | 20 301 | 24 095 |
| `install fzf@0.74.3` | 1 534 | 6 291 |
| `update` (buckets) | 4 487 | 6 353 |

Cada comando entregue arranca um PowerShell novo e o Scoop nele (3 a 5 s no Windows Sandbox, cerca de 1 s num PC), o
que o `scoop` escrito numa sessão não faz. Mais em [docs/rscoop.pt.md](../../docs/rscoop.pt.md) §20–25.

### O hook: o Scoop na tua sessão

O `rscoop-cli` é um programa à parte, e um programa não consegue correr nada dentro da sessão que o chamou: o que
entrega ao Scoop arranca um PowerShell novo com o Scoop dentro (cerca de 1 s), e uma aplicação com scripts precisa
de um para eles. O `scoop` escrito numa sessão do PowerShell corre o `scoop.ps1` nessa sessão, que já está aberta. O
hook tira a diferença: põe esta linha no perfil do PowerShell (o `notepad $PROFILE` abre-o):

```powershell
rscoop-cli hook | Out-String | Invoke-Expression
```

Define as funções `scoop` e `sco` (no PowerShell uma função vem antes do `sco.exe`, por isso o `sco` continua a
escrever-se igual). O `sco` aceita as opções como o programa (`sco --version` é a do rscoop-cli, `sco --fix` a
verificação), e o `scoop` como o Scoop (`scoop --version` é a do Scoop). Correm o rscoop-cli, que faz o que faz; o que entregaria ao Scoop deixa à função, que corre o
Scoop na sessão, sem PowerShell novo. E o `install`, o `update`, o `uninstall` e o `import` vão inteiros para o Scoop,
na sessão, quando uma aplicação do comando tem scripts: aí o Scoop, já carregado, é mais rápido. O resultado é o
mesmo que sem o hook (é o Scoop que o faz, como numa entrega). Não com `--root`, que a função não consegue passar ao
Scoop.

- **PowerShell 7 (pwsh) e Windows PowerShell 5.1**: igual. Cada um tem o seu perfil
  (`Documents\PowerShell\Microsoft.PowerShell_profile.ps1` e
  `Documents\WindowsPowerShell\Microsoft.PowerShell_profile.ps1`); o `$PROFILE` dá o certo em cada um. Com o hook o
  Scoop corre na edição da sessão, como o `scoop` correria.
- **cmd, Git Bash e outros terminais**: não há funções, por isso o `sco` é sempre o `sco.exe`, e uma entrega arranca
  um PowerShell, como sem o hook. Mas aí o `scoop` é o `scoop.cmd`, que arranca um em cada comando: o que o sco
  entrega custa o mesmo que o `scoop`, e o resto é muito mais rápido.

**Comandos que só leem**, na instalação das tabelas acima (definições por omissão, sem cores; o `scoop` é o
`scoop.ps1` na sessão, o `sco` o shim, o `sco, hook` a função), em ms; colunas 2–4 no pwsh 7, 5–7 no Windows
PowerShell 5.1:

| Comando | Scoop | sco | sco, hook | Scoop | sco | sco, hook |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 9 987 | 304 | 253 | 5 486 | 267 | 235 |
| `search ripgrep` | 2 521 | 205 | 156 | 2 431 | 191 | 146 |
| `info git` | 974 | 651 | 471 | 705 | 518 | 470 |
| `cat git` | 298 | 146 | 94 | 232 | 120 | 78 |
| `status --local` | 25 516 | 608 | 571 | 17 242 | 622 | 577 |
| `which git` | 184 | 123 | 84 | 169 | 140 | 89 |
| `prefix git` | 154 | 109 | 73 | 136 | 126 | 78 |
| `depends git` | 302 | 115 | 78 | 215 | 116 | 79 |
| `bucket list` | 2 172 | 445 | 406 | 2 562 | 437 | 406 |
| `bucket known` | 149 | 111 | 73 | 131 | 113 | 77 |
| `cache show` | 195 | 114 | 76 | 258 | 123 | 85 |
| `config` | 199 | 123 | 80 | 126 | 111 | 78 |
| `export` | 13 376 | 641 | 624 | 9 608 | 678 | 586 |
| `shim list` | 44 539 | 1 144 | 1 125 | 32 827 | 1 287 | 1 402 |
| `shim info git` | 230 | 208 | 217 | 187 | 215 | 174 |
| `alias list` | 161 | 117 | 82 | 142 | 115 | 78 |
| `checkup` | 204 | 123 | 80 | 161 | 134 | 78 |
| `help` | 455 | 124 | 85 | 442 | 119 | 76 |
| `help install` | 238 | 118 | 161 | 236 | 148 | 87 |
| `install -h` | 259 | 111 | 75 | 280 | 123 | 79 |
| `outdated` | — | 664 | 565 | — | 742 | 647 |
| `leaves` | — | 463 | 434 | — | 673 | 511 |
| `size git` | — | 541 | 505 | — | 560 | 511 |
| `sco scoop which git` (entregue ao Scoop) | 182 | 1 077 | 258 | 163 | 1 181 | 249 |

No cmd (`cmd /c …`, um cmd novo de cada vez, em ms):

| Comando | `scoop` (scoop.cmd) | `sco` |
|---|---:|---:|
| `list` | 12 495 | 315 |
| `search ripgrep` | 3 921 | 231 |
| `which git` | 1 367 | 163 |
| `export` | 18 957 | 710 |
| `shim list` | 43 946 | 1 161 |
| `sco scoop which git` (entregue ao Scoop) | 1 653 | 1 095 |

**Comandos que escrevem**, no Windows Sandbox (Windows PowerShell 5.1; cenário `bench`, a instalação igual à do
Scoop depois de cada passo), em ms:

| Comando | Scoop | sco | sco, hook |
|---|---:|---:|---:|
| `install` (9 aplicações) | 8 082 | 9 346 | 6 699 |
| `update <4 aplicações> --force` | 3 193 | 4 221 | 2 185 |
| `reset *` | 2 520 | 337 | 263 |
| `uninstall` (3 aplicações com scripts) | 775 | 3 490 | 662 |
| `uninstall ditto --purge` | 216 | 110 | 51 |
| `import` (9 aplicações) | 20 301 | 19 906 | 12 573 |
| `install fzf@0.74.3` | 1 534 | 1 324 | 881 |
| `bucket add versions` | 16 367 | 16 379 | 13 397 |
| `update` (buckets) | 4 487 | 967 | 840 |

O hook ganha cerca de 40 ms em cada comando (sem o shim) e cerca de 0,8 s no que é entregue; com ele, o rscoop-cli é
mais rápido do que o Scoop em todas as linhas.

## Verificar uma instalação

O `rscoop-cli checkup full` (depois do checkup do Scoop), ou o rscoop-cli só com estas opções, valida uma instalação do Scoop, esteja onde estiver, e indica o que está
estragado ou ainda aponta para uma raiz antiga do Scoop — por exemplo depois de mudar o Scoop de
`D:\Portable\scoop` para `E:\Portable\scoop`. Por omissão **não altera nada**: só lê ficheiros e o
registo. Com `--fix` corrige o que conseguir (ver [Correções](#correções)).

É a versão em Rust do `scoop-check` em Python, com as mesmas verificações, opções e
relatório, e duas utilizações do SQLite para ser mais rápido (ver [Rapidez](#rapidez)).

## Como correr

```bat
rscoop-cli checkup full
rscoop-cli checkup full --lang pt --skip configs
rscoop-cli checkup full --help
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
