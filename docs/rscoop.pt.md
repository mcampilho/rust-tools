# rscoop-cli completo — análise e plano

Escrito a 2026-11-27. **Estado (2026-11-28):** os comandos que instalam e removem iguais ao oficial nos quatro cenários
da Sandbox (secção 15) e nativos por omissão desde a 0.3.0 (lançada a 2026-11-28; secção 16).
**Antes:** fases 0 a 3 feitas e comparadas no Windows Sandbox (secção 12); fase 4 com `install`,
`update <app>` e `import` iguais ao oficial na Sandbox (secção 13); fase 5 com os extras (secção 14); versão 0.2.0
lançada a 2026-11-27 (com o comando `sco` no bucket).

## 1. Resumo

- **Objetivo:** o `rscoop-cli` passa a fazer o que o `scoop` faz, muito mais depressa, sobre a mesma instalação, de
  forma que se possa alternar entre os dois sem estragar nada.
- **Como:** de raiz neste workspace, com o Scoop oficial (v0.6.0, 2026-09-30) como especificação. Do bagger, hok, sfsu
  e hyperscoop aproveitam-se ideias, casos de teste e algum código, não a base.
- **Adoção:** desde o primeiro dia, um comando ainda não implementado é entregue ao `scoop.ps1`. O `rscoop-cli` é
  sempre utilizável e o Scoop oficial continua instalado.
- **PowerShell:** só quando um manifesto traz scripts, e então corre com as bibliotecas do próprio Scoop instalado.

## 2. Ponto de partida

### Tempos do Scoop oficial neste PC

Uma medição por comando, em `C:\Users\Miguel\scoop` (361 aplicações):

| Comando | Tempo | Meta para o rscoop |
|---|---:|---:|
| `pwsh` / `powershell` vazios | 0,56 s / 0,38 s | — |
| `scoop prefix git`, `which git` | 0,3 s | < 30 ms |
| `scoop help`, `info 7zip` | 1,2 s / 1,3 s | < 50 ms |
| `scoop search ripgrep` | 4,6 s | < 300 ms |
| `scoop list` | 10,7 s | < 150 ms |
| `scoop status --local` | 24,8 s | < 500 ms |

As metas são objetivos, não medições. Com o disco frio, o antivírus pesa mais do que o código (o `rscoop-cli` atual
demora 261 s na primeira verificação e 17 s nas seguintes), por isso é preciso uma cache própria.

### Há duas instalações do Scoop

`C:\Users\Miguel\scoop` (361 aplicações; é o `scoop` do PATH nesta sessão) e `E:\Portable\scoop` (1501 aplicações,
7212 manifestos em 15 buckets). O `rscoop-cli` tem de tratar bem as duas e de dizer sempre sobre qual está a agir.

### O que os manifestos exigem

| | Instaladas em `E:` (1499) | Todos os buckets (7212) |
|---|---:|---:|
| Com scripts PowerShell | 516 (34 %) | 3354 (47 %) |
| `shortcuts` | 731 | 3337 |
| `persist` | 369 | 2154 |
| `installer` / `uninstaller` | 77 / 80 | 1004 / 745 |
| `innosetup` | 63 | 191 |

Os scripts usam funções internas do Scoop: `Expand-7zipArchive`, `Expand-MsiArchive`, `Expand-DarkArchive`,
`installed`, `appdir`, `ensure`, `shim`, `get_config`, `Add-Path`, `info`, `error`… Um terço das aplicações não se
instala corretamente sem elas.

## 3. Os projetos existentes

| Projeto | Último commit | O que é | Licença |
|---|---|---|---|
| Scoop oficial | 2026-09-30 (v0.6.0) | a referência, ~8 mil linhas de PowerShell | Unlicense ou MIT |
| bagger | 2026-11-03 (1.3.1) | derivado do hok; quase todos os comandos; ~25 mil linhas, 176 testes | Apache-2.0 (biblioteca MIT/Apache) |
| hok | 2026-10-21 (0.1.0-beta.7) | base do bagger; bem estruturado, mas incompleto | Apache-2.0 (biblioteca MIT/Apache) |
| sfsu | 2026-10-20 (1.18.1) | versões rápidas dos comandos de consulta; o autor procura quem o mantenha | MIT/Apache |
| hyperscoop | 2026-10-29 (4.5.7) | `hp`: muitos comandos extra, em evolução própria | MIT |
| scoop-rs | 2021-08-29 | protótipo antigo que deu origem ao hok | MIT/Apache |

### bagger: promissor, mas não é compatível

Lido no código (`crates/scoop-rs`):

- **Não cria os shims nativos.** Para um `.exe` escreve só `nome.cmd`, nunca o par `nome.exe` + `nome.shim`. Deixam
  de funcionar os programas que lançam outro diretamente (`CreateProcess("git.exe")`), e os programas gráficos passam
  por uma consola.
- Perante um shim de outra aplicação **salta**, em vez de o substituir guardando-o como o Scoop faz.
- Não atualiza o próprio Scoop, e não há referências a `hold_update_until`, `autostash_on_conflict` nem ao
  `scoop.db`.
- Dependências pesadas (libgit2, libcurl, SQLite): `.exe` anunciado de 8,5 MB, acima da meta de 5 MB.

Tens o bagger instalado; em `E:\Portable\scoop\shims` não há nenhum shim ao estilo dele.

**Aproveitar:** a lista de funções recriadas para os scripts (como inventário do que testar), os casos de teste de
transações, atualização e remoção parcial, o resolvedor de dependências (`dag.rs`, do hok) e o `SCOOP_FEATURES.md`
como lista de verificação.

### Os outros

- **sfsu:** a melhor ideia é o `sfsu hook`, uma função `scoop` no perfil do PowerShell que desvia só os comandos
  suportados e deixa o resto ao Scoop. Também `outdated`, buckets sem uso e saída em JSON.
- **hyperscoop:** boas ideias de comandos (`uses`, `leaves`, `missing`, `size`, instalação com reversão se falhar).
  Não seguir: escreve os nomes antigos `install.json`/`manifest.json`, a biblioteca não refere `no_junction` nem
  `use_isolated_path`, e extrai um 7-Zip embutido para a pasta temporária.
- **hok:** separação limpa entre biblioteca (sessão e eventos) e linha de comandos.

## 4. Contrato de compatibilidade

O que tem de ficar igual ao Scoop oficial. Cada ponto tem um teste.

**Raiz e configuração**

- Raiz: `SCOOP`, depois `root_path`, depois a pasta onde o Scoop está (`…\apps\scoop\current`), depois `~\scoop`.
  Global: `SCOOP_GLOBAL`, `global_path`, `%ProgramData%\scoop`. Cache: `SCOOP_CACHE`, `cache_path`, `<raiz>\cache`.
- `config.json` portátil em `<raiz>\config.json` passa à frente de `~\.config\scoop\config.json`.
- O `rscoop-cli` atual não considera a localização do Scoop nem o `config.json` portátil: corrigir já na fase 0.
- Respeitar as chaves do `scoop config` (proxy, `private_hosts`, `gh_token`, `aria2-*`, `no_junction`,
  `use_isolated_path`, `default_architecture`, `shim`, `use_external_7zip`, `use_lessmsi`, `use_sqlite_cache`,
  `ignore_running_processes`, `force_update`, `update_nightly`, `show_manifest`, `hold_update_until`,
  `scoop_repo`, `scoop_branch`, `last_update`, `alias`) e preservar as desconhecidas ao gravar.

**Disco**

- `apps\<app>\<versão>`; `current` é uma junção só de leitura (ou não existe, com `no_junction`).
- `scoop-install.json` e `scoop-manifest.json` (ler também os nomes antigos); JSON como o Scoop o escreve (UTF-8 sem
  BOM, CRLF, 4 espaços).
- Shims: um formato por tipo (`.exe`+`.shim`, `.cmd`, `.ps1`, `.jar`, `.py`, bash); o `shim.exe` copiado do núcleo do
  Scoop segundo `shim`; subsistema gráfico acertado; o shim substituído fica `nome.shim.<app>` e é reposto ao remover.
- `persist`: junção para pastas, ligação física para ficheiros, `.original` quando há dados nos dois lados.
- Cache: `app#versão#sha7.ext` (e o nome antigo, ao ler).
- Atalhos em `Scoop Apps`, com subpastas; módulos em `modules` e `PSModulePath`.
- PATH e variáveis no registo, `REG_EXPAND_SZ` quando há `%`, com `WM_SETTINGCHANGE`.

**Comportamento**

- Comparação de versões igual (portar os testes `Scoop-Versions.Tests.ps1`), incluindo `nightly`.
- Ordem dos buckets (os conhecidos primeiro, pela ordem do `buckets.json`), pasta `deprecated`, `app@versão` pelo
  `scoop.db` e pelo histórico git.
- Ordem exata da instalação: descarregar, verificar a soma, extrair, `pre_install`, `installer`, `current`, shims,
  atalhos, módulos, ambiente, `persist`, `post_install`, gravar os dois JSON.
- `hold`, instalação falhada, processos a correr, direitos para `--global`, atualização automática com mais de 3 h,
  recurso de arquitetura em ARM64.
- Se `use_sqlite_cache` estiver ligado, manter o `scoop.db` atualizado.

Não precisa de ser igual byte a byte: o texto no ecrã. O `export` tem de ser igual, para o `import` funcionar nos dois
sentidos.

## 5. Arquitetura

```
crates/rt-scoop        a biblioteca: raiz e configuração, manifestos, versões, buckets, estado
                       instalado, shims, junções, persist, ambiente, atalhos, transações
apps/rscoop-cli        argumentos (os mesmos do scoop), saída (texto e --json), en/pt/es
```

O `rt-scoop` serve depois o rlaunch, o rinst e o rclean, que já têm cada um o seu conhecimento do Scoop.

| Assunto | Escolha | Porquê |
|---|---|---|
| Scripts de manifestos | um PowerShell por aplicação, que carrega `apps\scoop\current\lib\*.ps1`, mantém as variáveis entre `pre_install` e `post_install` e só arranca se houver scripts | compatibilidade exata sem recriar as funções |
| git | o `git.exe` do Scoop | configuração, proxy e credenciais do utilizador; sem libgit2 |
| Extração | os mesmos programas do Scoop (7-Zip, msiexec ou lessmsi, innounp, dark) | mesmos resultados; o tempo está no 7-Zip, não em quem o chama |
| Descargas | WinHTTP (`rt_sys::net`, a que falta gravar em ficheiro, cabeçalhos e progresso), várias em paralelo; aria2 se a configuração o pedir | sem libcurl |
| JSON | `serde_json` com a ordem preservada | ler e gravar manifestos e configuração |
| Cache | SQLite próprio, por tamanho e data (como hoje) | `list`, `search` e `status` imediatos |
| Concorrência | um bloqueio por raiz | o Scoop não tem; evita duas instâncias do rscoop ao mesmo tempo |

Tamanho: o atual tem 2,4 MB. Estimo que o completo fique abaixo de 5 MB, a confirmar na fase 1.

**Regras do repositório que mudam:** o `rscoop-cli` passa a usar a rede e a apagar e instalar ficheiros. Precisa da tua
aprovação explícita e de ficar escrito no `CLAUDE.md`.

## 6. Fases

Cada fase termina utilizável, com testes e comparação com o Scoop oficial.

### Fase 0 — fundamentos

`rt-scoop` com raiz, configuração, manifestos, versões, buckets e estado instalado. Entrega ao `scoop.ps1` de tudo o
que não estiver feito. Um script de comparação que corre o mesmo comando nos dois e compara o `--json`/os dados.

### Fase 1 — consulta (não escreve nada)

`list`, `search`, `info`, `cat`, `status` (primeiro `--local`), `which`, `prefix`, `depends`, `home`, `help`,
`bucket list|known`, `cache show`, `config` (ler), `export`, e `checkup`.

O **`checkup`** junta o oficial (bucket `main`, caminhos longos, modo de programador, 7-Zip, innounp, dark, NTFS,
exclusões do Defender) às dez verificações atuais e ao `--fix`. As opções de hoje continuam a funcionar sem subcomando.

### Fase 2 — escrever sem instalar

`update` (Scoop e buckets, em paralelo), `status` com rede, `bucket add|rm`, `download`, `cache rm`, `config` (gravar),
`hold`/`unhold`, `cleanup`, `alias`.

### Fase 3 — a maquinaria, em operações com volta

`shim`, `reset`, `uninstall`: shims, junções, `persist`, ambiente, atalhos, módulos e o anfitrião de scripts.

### Fase 4 — instalar e atualizar

`install`, `update <app>|*`, dependências, `app@versão`, manifestos por URL ou ficheiro, `--global`, `import`. Com
reversão quando algo falha a meio, desde que o estado final de um sucesso seja o do Scoop.

### Fase 5 — extras

Descargas paralelas entre aplicações, `uses`, `leaves`, `size`, buckets sem uso, `outdated`, `hook` para o perfil do
PowerShell, `virustotal`, `create`.

**Fora do plano:** as ferramentas de quem mantém buckets (`checkver`, `autoupdate`, `checkhashes`, em `bin\`).
Continuam as oficiais.

## 7. Como garantir a compatibilidade

1. **Testes portados** dos `*.Tests.ps1` oficiais (versões, manifestos, dependências, opções, extração).
2. **Testes de unidade** em árvores falsas em `target\`, com registo em memória, como hoje.
3. **Comparação diferencial:** instalar, atualizar e remover a mesma lista de aplicações com o `scoop` e com o
   `rscoop-cli` em duas raízes iguais e comparar os ficheiros, shims, junções, atalhos e variáveis. O Scoop oficial
   escreve no registo verdadeiro, por isso isto pede uma máquina descartável (Windows Sandbox, se o ativares).
4. **Interoperação:** instalar com um e atualizar ou remover com o outro, nos dois sentidos.
5. **Acompanhar o oficial:** registar o commit de referência e rever o que muda em `lib\` e `libexec\` a cada versão.

Até a fase 4 passar estes testes, não usar o `install`/`uninstall` do `rscoop-cli` na instalação de 1501 aplicações.

## 8. Riscos

- **Alvo em movimento:** o Scoop mudou há pouco os nomes dos JSON; os projetos parados ficaram para trás por isso.
- **Scripts de manifestos** podem fazer qualquer coisa, incluindo terminar o processo ou pedir uma resposta: o
  anfitrião tem de aguentar os dois casos.
- **Antivírus:** o Bitdefender deste PC já matou executáveis recém-compilados; os testes ficam dentro do projeto.
- **Nome:** já existe o "Rscoop" (interface gráfica, AmarBego), que tens instalado. O `rscoop-cli` não colide, mas um
  nome curto `rscoop` colidiria.

## 9. Decisões

1. **Rede e escrita no `rscoop-cli`.** Recomendo aprovar, limitado ao que o `scoop` faz: git dos buckets, os URL dos
   manifestos e a API do VirusTotal só quando pedida.
2. **Nome para escrever.** O nome fica `rscoop-cli` (decidido: evita o "Rscoop" e segue as ferramentas `-cli`).
   Recomendo que o manifesto do bucket crie também o comando curto `sco`, livre neste PC e nos teus buckets
   (`"bin": ["rscoop-cli.exe", ["rscoop-cli.exe", "sco"]]`); quem preferir outro usa
   `scoop shim add <nome> rscoop-cli`.
3. **Onde experimentar as fases 3 e 4.** Recomendo Windows Sandbox para a comparação e uma raiz de ensaio para o dia
   a dia.
4. **Modelos.** Sonnet 5.5 nas fases 0, 1, 2 e 5; Opus 5.5 nas fases 3 e 4, com revisão do `rt-scoop` antes.

A rede e a escrita (ponto 1) ainda não são usadas: confirmar ao começar a fase 2 e registar então a regra no
`CLAUDE.md`.

## 10. Fases 0 e 1: o que ficou

Crate `rt-scoop` e os comandos `list`, `search`, `info`, `cat`, `status --local`, `which`, `prefix`, `depends`,
`home`, `bucket list|known`, `cache show`, `config`, `export`, `checkup` e `help`; o resto é entregue ao Scoop.
Executável de 2,8 MB, sem cache nova (não foi precisa).

Comparado com o Scoop oficial (`apps/rscoop-cli/compare.ps1`) nas duas instalações: `list`, `status --local`,
`search`, `bucket known`, `cache show`, `depends`, `prefix` e `info` iguais; `checkup` com o mesmo resultado. Única
diferença: em `E:`, o `bucket list` oficial fica sem a origem, porque o git recusa repositórios de outro utilizador do
Windows.

Diferenças deliberadas ou por fazer:

- `search` sem resultados não consulta no GitHub os buckets conhecidos.
- `info -v` não mostra o tamanho da descarga.
- Manifestos de um endereço web não são lidos (`status` dá-os como atualizados).
- `which` não conhece os aliases nem as funções do PowerShell.
- O manifesto `bucket/rscoop-cli.json` cria também o comando `sco` (desde a 0.2.0).

## 11. Fase 2: o que ficou

`update` (Scoop e buckets), `status` com rede, `bucket add|rm`, `download`, `cache rm`, `config` (gravar),
`hold`/`unhold`, `cleanup` e `alias`. Executável de 3,0 MB. O `rt_sys::net` ganhou a descarga para ficheiro, que segue
os redirecionamentos um a um e volta a decidir os cabeçalhos em cada endereço.

Entregue ao Scoop, de propósito: atualização que reponha ou substitua repositórios (Scoop ou bucket `main` sem git,
outro repositório ou ramo configurado, sem o shim do Scoop), `use_sqlite_cache`, `use_isolated_path`, `app@versão`,
manifestos de um endereço da web, descargas com `proxy`, FTP, FossHub, metalink ou release privado do GitHub.

Mais cauteloso do que o oficial: nomes de bucket só simples; `cleanup` sem versão atual conhecida não apaga; remoção
que nunca segue ligações; um `config.json` ilegível não é reescrito.

Desvios conhecidos do oficial (revisão de 2026-11-27, deixados de propósito):

- `update` sem o bucket `main`: o oficial aborta ("Failed to remove local 'main' bucket", porque o `rm_bucket` de um
  bucket que não existe devolve 1); aqui os outros buckets são atualizados.
- `update` com um bucket cujo `pull` falha: o oficial não dá por isso e sai com 0; aqui avisa e sai com 1 (o
  `last_update` é gravado na mesma, como no oficial).
- `scoop config <nome> 8` guarda o número 8 e `$true` guarda `true`, como quando o `scoop` é chamado do PowerShell;
  chamado do `cmd`, o oficial guardaria os textos `"8"` e `"$true"`.
- Uma ligação física só de leitura do `persist` é apagada e o ficheiro guardado mantém o atributo (o
  `std::fs::remove_file` do Rust 1.100 apaga sem o tirar); o `Remove-Item -Force` do oficial tira-o ao ficheiro
  guardado. A junção `current` só de leitura perde o atributo ela própria (`attrib -R /L`); a versão para onde aponta
  não é tocada (testado).

Na mesma revisão: o `bin` de um manifesto passou a levar como argumentos todos os elementos depois do nome
(`$target, $name, $arg = $item`), que o Scoop escreve no `.shim` separados por espaços; o `remove_tree` passou a tirar
o atributo só de leitura às pastas também para lá dos 260 caracteres; o `update -q` entregue ao Scoop leva o `-q`.
Ficou por tratar (menor): no Linux, o `rt_sys::net::download` deixa o `curl` seguir os redirecionamentos com os mesmos
cabeçalhos e sem limite de tempo; um redirecionamento relativo só com `?…` e um `Location` de mais de 8192 caracteres
falham; o `checkup --json` com `--help` ou `--version` não dá JSON válido.

Ensaiado só em instalações fictícias, com repositórios git no disco e um servidor HTTP local. Nas instalações
verdadeiras só correram comandos de leitura. Por experimentar: `update` e `status` contra o GitHub, uma descarga
HTTPS verdadeira, o aria2, e o `-g` como administrador.

Diferenças por tratar: o `update` não volta a criar o shim do Scoop nem a verificar a pasta dos shims no `PATH`
(fase 3); em `E:`, o git recusa os repositórios enquanto o proprietário das pastas for o SID antigo.

## 12. Fase 3: o que ficou

Feito a 2026-11-27 (Opus 5.5). Executável de 3,4 MB.

**No `rt-scoop`** (cada função diz a do Scoop que segue):

- `shims`: o `shim` oficial para cada tipo (`.exe`/`.com` → cópia do `shim.exe` escolhido por `shim` mais `.shim`
  com `path`/`args`, subsistema gráfico copiado, `System32`↔`Sysnative` para um `shim.exe` de 32 bits; `.bat`/`.cmd`,
  `.ps1` (caminho relativo a partir da pasta dos shims, ou absoluto noutro disco), `.jar`, `.py` e o resto para
  `bash`, cada um com o `.cmd` e o script `sh` ao lado, com os mesmos textos e fins de linha). O shim de outra
  aplicação fica como `nome.ext.<app>` (`warn_on_overwrite`) e o `rm_shim` repõe o mais recente.
  `Get-ShimTarget`, `get_app_name`, `Get-PESubsystem`/`Get-PEMachine`.
- `links`: `link_current`/`unlink_current` (junção só de leitura na própria junção), `persist_data` (junção para
  pastas, ligação física para ficheiros, `.original`, pasta vazia quando não há nada), `unlink_persist_data` (junções e
  ficheiros com mais de um nome), `persist_permission` (`icacls … /grant:r *S-1-5-32-545:(OI)(W)`), módulos.
- `env`: `Split-PathLikeEnvVar` com o `-like`, `Add-Path`, `Remove-Path`, `Set-EnvVar` (`REG_EXPAND_SZ` com `%`, a
  espécie antiga, apagar quando fica vazia, `WM_SETTINGCHANGE`), `env_add_path`/`env_rm_path` com
  `use_isolated_path`, `env_set`/`env_rm`. O `ExpandString` dos valores de `env_set` é feito aqui para `$nome`,
  `${nome}` e `$env:NOME`; outra coisa (`$(…)`, um acento grave, `$HOME`) entrega o `reset` inteiro ao Scoop.
- `shortcuts`: `Scoop Apps` e subpastas, alvo e ícone que têm de existir, `$dir`/`$original_dir`/`$persist_dir`.
- `system`: o que sai das pastas do Scoop, num trait — `WinSystem` (registo, `IShellLinkW`/`IPersistFile` como o
  `WScript.Shell`, pastas conhecidas, processos) e `FakeSystem` para os testes.
- `hooks`: o anfitrião dos scripts. Um PowerShell por aplicação (`pwsh` se houver, como o `delegate`) carrega as
  bibliotecas que o `scoop.ps1` e o comando carregam, define as variáveis do comando (`$cmd = 'uninstall'`, que 580
  manifestos com scripts de remoção consultam, `$app`, `$dir`, `$manifest`, `$architecture`…) e recebe as linhas a
  correr por pipes anónimos herdados; a consola fica livre para o que os scripts escrevem e para o `Read-Host`. As
  linhas são as funções do próprio Scoop (`Invoke-HookScript`, `Invoke-Installer -Uninstall`), na mesma sessão,
  por isso o `$global:` passa de um script para o seguinte, como no oficial. Um `exit`, um `abort` ou um erro que
  pare o PowerShell acabam o comando com o mesmo código.

**No `rscoop-cli`:** `shim add|rm|list|info` (o `alter`, que pede uma escolha, é do Scoop), `reset` e `uninstall`
(o de `scoop` é do Scoop). A ordem do `uninstall` é a do oficial; o `reset` decide antes de mexer se o entrega ao
Scoop. **O `reset` e o `uninstall` só são nativos com `RSCOOP_NATIVE=1`** até passarem a comparação diferencial
(secção 7); sem isso continuam a ir para o Scoop.

**Comparado:** `compare.ps1` passou a comparar também o `shim list`: 873 shims iguais em `C:\Users\Miguel\scoop`
(nome, caminho, origem, alternativas, global, escondido), em 1,3 s contra 41 s. O `IsHidden` conta com os aliases e
funções do PowerShell por omissão (`pwsh` 7 e 5.1, listas fixas) e com as funções das bibliotecas do Scoop. Os
atalhos reais por COM foram lidos de volta com o leitor de `.lnk`; o registo verdadeiro não foi tocado.

**Desvios conhecidos:**

- Um `bin` de um só elemento (`["x.exe"]`) não tem nome no `rm_shims` oficial e o shim fica; aqui sai.
- `persist_data` pára no primeiro erro (por exemplo, um `.original` que é uma pasta); o oficial escreve o erro e
  continua.
- O `current` que seja uma pasta verdadeira, no fim do `uninstall`, é removido; o oficial pára com um erro.
- `shim add` por cima de um shim de uma aplicação, com um alvo de fora do Scoop: o oficial apaga o shim antigo
  (`"$shim."` é o próprio ficheiro no Windows); aqui o antigo fica de lado como `nome.ext.<app>`.
- Sem manifesto instalado, o `uninstall` segue com um manifesto vazio (o oficial parava no `Invoke-HookScript`).

**Por fazer:** o `update` voltar a criar o shim do Scoop. (A comparação no Windows Sandbox, abaixo, já correu.)

### Comparação no Windows Sandbox (preparada a 2026-11-27, por correr)

`apps/rscoop-cli/sandbox/`: `sandbox.ps1` (no PC), `inside.ps1` (na Sandbox), `snapshot.ps1` (a fotografia).

```powershell
./apps/rscoop-cli/sandbox/sandbox.ps1                 # os dois lados e a comparação (target\sandbox\report.txt)
./apps/rscoop-cli/sandbox/sandbox.ps1 -Side rscoop    # só um lado outra vez
./apps/rscoop-cli/sandbox/sandbox.ps1 -CompareOnly    # só a comparação
./apps/rscoop-cli/sandbox/sandbox.ps1 -Side rscoop -KeepOpen   # a Sandbox fica aberta, para ver
./apps/rscoop-cli/sandbox/sandbox.ps1 -Scenario all            # os quatro cenários (secção 15)
# Desde a fase 4 os passos são seis: 1-installed (`install`), 2-updated (`update --force`), 3-reset,
# 4-uninstalled, 5-official e 6-imported (`import`); o git e os buckets continuam a ser postos pelo Scoop.
```

- Duas Sandboxes novas, uma depois da outra, com o Scoop em `C:\scoop` nas duas. Os passos são os mesmos, só muda
  quem faz os passos 2 e 3: `1-installed` (o instalador do Scoop, `git`, o bucket `extras` e as aplicações, pelo
  Scoop), `2-reset` (o mesmo estrago — junções `current`, shims, atalhos, variáveis do `env_set` e pastas das
  aplicações no `PATH` — e `reset *`), `3-uninstalled` (`uninstall` de quatro aplicações, a última com `--purge`),
  `4-official` (o Scoop remove o resto: a interoperação).
- Aplicações por omissão: `jq`, `which`, `psutils`, `gsudo`, `oh-my-posh`, `notepadplusplus`, `everything`,
  `posh-git`, `ditto` (mais `git` e `7zip`), escolhidas por terem, entre elas, shims `.exe` de consola e com janela e
  `.ps1`, `bin` com nome e argumentos, atalhos, `persist` de pastas e ficheiros, `env_set`, `env_add_path`,
  `pre_uninstall`, `uninstaller` e módulos do PowerShell. `-Apps` e `-First` mudam a lista.
- O primeiro lado guarda os commits dos buckets em `pins.json` e o segundo usa-os: as mesmas versões dos dois lados.
- A fotografia: os ficheiros, pastas e ligações da raiz (sem `cache`, `buckets` nem o próprio Scoop) com tamanho,
  só de leitura, destino das ligações, número de nomes e o conteúdo dos shims, do `persist` e dos JSON das
  aplicações; as variáveis do utilizador; `HKCU\Software\Classes`, `Run` e `Uninstall`; os atalhos de `Scoop Apps`.
- **Descarrega da Internet, dentro das Sandboxes:** o instalador (`get.scoop.sh`), o Scoop, o git, os buckets `main`
  e `extras` e as aplicações — umas centenas de MB, guardadas em `target\sandbox\share\cache` para a vez seguinte.
  No PC só se escreve em `target\sandbox`.
- Experimentado aqui: a fotografia (numa instalação fictícia) e a comparação (com uma diferença feita de propósito).
  Primeira volta (2026-11-27): o passo 1 do lado oficial correu (11 aplicações, 11 272 entradas); parou no estrago
  por erro do script, e mostrou que o instalador traz o `main` em zip (agora volta a ser posto com git) e que desligar
  a Sandbox por dentro dá "connection to the sandbox was lost" no Windows 10 (agora é o PC que a fecha).
- Segunda volta (2026-11-27), os quatro passos dos dois lados: **tudo igual** (11 272 ficheiros, pastas e ligações,
  as variáveis, 3682 linhas do registo, os atalhos) **menos uma linha**: o `uninstall` do rscoop-cli deixava a
  ligação `modules\posh-git`. Aponta para `current`, que o `uninstall` já tirou; o `exists()` seguia a ligação
  partida e dizia que não estava lá (o `Test-Path` do oficial diz que está). Corrigido no `uninstall_psmodule`, com
  teste.
- Terceira volta (2026-11-27, só o lado `rscoop`, com as mesmas versões): **os quatro passos iguais** — 11 272,
  11 272, 10 956 e 60 entradas na raiz, as variáveis, o registo e os atalhos; códigos de saída 0 dos dois lados.
  O `reset` e o `uninstall` continuam atrás de `RSCOOP_NATIVE=1` até o utilizador decidir tirá-lo.

## 13. Fase 4: o que ficou (em curso)

Começada a 2026-11-27 (Opus 5.5). Executável de 3,5 MB.

**Feito:** `install` e `update <app>|*`, atrás de `RSCOOP_NATIVE=1` como os da fase 3.

- `install` (`cmd/install.rs`): opções `-g -i -k -s -u -a`, as dependências e os ajudantes (`Get-Dependency`),
  o aviso de já instalada, `prune_installed`, o aviso do aria2, e para cada aplicação o `install_app` na ordem do
  oficial. Feito aqui: a descarga para a cache e a soma (o mesmo código do `download`, com aria2 quando o Scoop o
  usaria), a cópia para a pasta da versão, `ensure_install_dir_not_in_path`, `current`, shims, atalhos, módulo,
  `env_add_path`, `env_set` (no código do Scoop quando o valor é uma expressão), `persist`, o `scoop-manifest.json`
  (cópia byte a byte) e o `scoop-install.json` (`bucket`, depois `architecture`, CRLF), as notas e as sugestões.
  No código do próprio Scoop, num PowerShell por aplicação: `Invoke-Extraction` (7-Zip, msi, Inno Setup, dark e
  zip sem 7-Zip, tal e qual), `pre_install`, `Invoke-Installer` e `post_install`, com as variáveis do
  `install_app` (`$cmd`, `$app`, `$version`, `$dir` — a pasta da versão, depois `current` —, `$original_dir`,
  `$persist_dir`, `$fname`, `$manifest` pelo `Get-Manifest`…).
- `update` (`cmd/update_apps.rs`): a lista como o oficial (desatualizadas, fixadas, já na última versão, `*` e
  `-a`, `-g`, `-f`, `-q`), e para cada uma: a versão nova para a cache com a soma, depois a antiga desligada como no
  `uninstall` mas sem apagar a pasta (fica para o `cleanup`; com `-f` e a mesma versão vai para `_<versão>.old`),
  os scripts dela com `$cmd = 'update'` e as variáveis do `update` (`$old_version`, `$old_manifest`…), e a nova
  instalada no mesmo PowerShell, com as dependências que faltem.
- Vai inteiro para o Scoop: `app@versão`, manifestos de um ficheiro ou endereço (e as aplicações instaladas assim),
  a cache SQLite, `show_manifest`, um proxy, descargas FTP/FossHub/release privado, e uma instalação falhada (que o
  oficial repara com `reset` ou `uninstall`).

**Testado:** em instalações fictícias, com um servidor HTTP local e a biblioteca do Scoop falsa: dependência
instalada primeiro, a soma conferida, a cópia, os scripts pela ordem certa e com as variáveis certas, os dois JSON
iguais aos do oficial, a remoção a seguir; o `update` da 1.0 para a 2.0 (scripts de remoção com `$cmd = 'update'`,
a 1.0 fica, `current` na 2.0, variáveis novas) e o `--force` da mesma versão.

**Comparado na Sandbox** (2026-11-27, as mesmas 11 aplicações, cinco passos, instalação e `update --force` feitos pela
ferramenta de cada lado): **tudo igual** — 11 272, 11 541, 11 543, 10 969 e 60 entradas na raiz, as variáveis, o
registo e os atalhos; códigos de saída 0. A primeira volta mostrou um erro do `inside.ps1` (a lista passada ao
`scoop` como um só argumento; o `update` oficial não tinha corrido), corrigido.

- `import` (`cmd/import.rs`, 2026-11-27): as definições (`set_config`: `"true"`/`"false"` passam a booleanos, o nome a
  minúsculas), os buckets (`bucket add`; um que já exista é dito e o resto segue) e as aplicações, cada uma como um
  `install` à parte (uma que falhe não pára as outras, como o `& scoop-install.ps1` do oficial), com `--global` e
  `--arch` tirados do `Info`, e `hold` se estava fixada. `<auto-generated>` dá `app@versão`, que vai para o Scoop;
  um ficheiro de um endereço e `use_isolated_path` nas definições também. Testado numa instalação fictícia; na
  Sandbox há um passo 6 (`6-imported`: o `import` do `scoop export` do passo 1 depois de o Scoop ter removido tudo).

  Na Sandbox (2026-11-27, os dois lados, seis passos): **tudo igual** também no `6-imported` (11 312 entradas, as
  variáveis, o registo e os atalhos); códigos de saída 0.

- Reversão (2026-11-27): o oficial deixa uma instalação falhada, que o `install` seguinte apaga com um `uninstall`;
  aqui isso faz-se logo. Se o `install_app` falha depois de criar a pasta da versão (descarga, soma, extração,
  scripts, ligações), `install::roll_back` tira o que a aplicação já tinha posto — shims (os de outra aplicação voltam),
  atalhos, `current` se aponta para esta versão, módulo se é o dela, `PATH`, variáveis do `env_set`, ligações do
  `persist` e a pasta da versão; os dados persistidos ficam. Num `update`, se a versão nova falha depois de a antiga
  ter sido desligada, a antiga volta a estar em uso (o `reset` dela; com `--force` a `_<versão>.old` volta ao lugar).
  O que os scripts já fizeram (o `uninstaller` da versão antiga, um `pre_install`) não se desfaz. Testado com um
  `post_install` que falha, no `install` e no `update`; a Sandbox voltou a dar os seis passos iguais (a reversão só
  muda o caminho da falha, que o oficial não tem igual).

**Por fazer:** descargas em paralelo entre aplicações (fase 5);
decidir quando sai o `RSCOOP_NATIVE=1`.

## 14. Fase 5: o que ficou

Começada a 2026-11-27 (Opus 5.5). Executável de 3,5 MB. Comandos que o Scoop não tem; só leem, menos as descargas.

- **Descargas em paralelo** (`download::prefetch`): o `install` de várias aplicações (com as dependências) e o
  `update` de várias descarregam primeiro, quatro de cada vez, o que não está na cache; depois cada uma instala-se
  como antes e confere a soma do que encontra na cache. O que falhe aqui é descarregado outra vez pela instalação,
  que diz porquê. Não com aria2 (que já faz as suas ligações) nem com `--no-cache`.
- **`outdated`**: as aplicações com versão mais recente no bucket (o `app_status` do `status`), com fixadas e globais
  marcadas; `--json`. 1,9 s nas 360 de `C:`.
- **`leaves`** e **`uses <app>`**: quem precisa de quem, pelas `depends` do manifesto instalado e pelos ajudantes
  que o Scoop acrescenta (`rt_scoop::resolve::needs`: 7-Zip, lessmsi, innounp ou innounp-unicode, dark ou
  wixtoolset). 1,4 s.
- **`size [app…]`**: a pasta de cada aplicação (todas as versões, sem seguir ligações), o `persist` e a cache dela,
  da maior para a menor; `--json` em bytes. Lê o disco todo: 56 s nas 360 de `C:` a frio.
- **`bucket unused`**: os buckets locais de onde não veio nenhuma aplicação instalada.
- **`hook`**: escreve uma função `scoop` para o perfil do PowerShell (`rscoop-cli hook | Out-String |
  Invoke-Expression`) que manda tudo ao `rscoop-cli`: sem argumentos dá a ajuda, uma opção primeiro vai ao Scoop
  (`--version`), o resto como está. Diferença: um comando entregue ao Scoop corre noutro processo, por isso o que ele
  muda na sessão (o `PATH` do próprio terminal) só se vê num terminal novo.

**Fora:** `virustotal` e `create` são do Scoop e continuam a ir para ele (o `virustotal` pediria a API do
VirusTotal, que a regra de rede do repositório não dá ao `rscoop-cli`).

**Testado:** os extras numa instalação fictícia (desatualizada e fixada, dependência, tamanhos e cache, bucket sem
uso, o texto do `hook`) e as duas descargas do teste do `install` feitas ao mesmo tempo; nas instalações verdadeiras
só as leituras e o `hook` numa sessão à parte. Na Sandbox, com a cache vazia antes do lado `rscoop`:
10 ficheiros descarregados ao mesmo tempo no `install` e os seis passos iguais aos do oficial. (A cache é partilhada:
o lado que corre primeiro enche-a; para repetir, apagar `target\sandbox\share\cache` antes de `-Side rscoop`.)

## 15. Comparação alargada e o que faltava (2026-11-28)

**Os três pontos por fazer:**

- O `update` volta a criar os shims do próprio `scoop` no fim, como o `Sync-Scoop` (`shim "$currentdir\bin\scoop.ps1"`).
- As aplicações instaladas a partir de um endereço da web: o `status`, o `outdated` e o `update` vão buscar o manifesto
  a esse endereço (o `url_manifest`; um caminho `\\servidor\…` lê-se do disco), e uma que não responda conta como
  removida, como no oficial. A regra de rede do `CLAUDE.md` da raiz diz-o.
- `app@versão` (`cmd/versions.rs`): o ficheiro do bucket se já tem essa versão, senão o histórico git do bucket
  (`show HEAD`, `log -G`, `log -S`, como o `Find-HistoricalManifestInGit`), escrito em `<raiz>\workspace\<app>.json`; a
  aplicação fica "de um caminho" (`url` antes de `architecture` no `scoop-install.json`, a ordem do Windows PowerShell;
  o manifesto guardado com uma linha a mais no fim, como o `Out-UTF8File`). O que só o `autoupdate` faria, e o
  `use_git_history` desligado, ficam com o Scoop.

**Cenários da Sandbox** (`sandbox.ps1 -Scenario default|global|settings|heavy|all`; a fotografia passou a ter a raiz
global, as variáveis da máquina, o menu Iniciar de todos e as definições do Scoop sem o `last_update`):

| Cenário | O que tem | Resultado |
|---|---|---|
| `default` | as 11 aplicações de antes, e no fim `fzf@0.74.3` do histórico | igual nos sete passos |
| `global` | 5 aplicações com `--global` (`C:\ProgramData\scoop`, `HKLM`, menu de todos) | igual |
| `settings` | `no_junction` e `use_isolated_path` ligados | igual |
| `heavy` | `python` (instalador por dark/msi, `pip` no `post_install`), `vscode`, `windows-terminal` | igual, depois das correções abaixo |

**O que as voltas mostraram (corrigido):**

- O `update` oficial grava `scoop_repo` e `scoop_branch` sempre que arranca, também quando só atualiza aplicações.
- `Add-Path` numa variável que não existe deixa um `;` no fim (o `Split-PathLikeEnvVar` com um valor nulo).
- Os scripts correm numa sessão do PowerShell que não via as mudanças feitas aqui ao `PATH` e às variáveis; no oficial,
  o `Add-Path`, o `Remove-Path`, o `env_set` e o `env_rm` mudam também a sessão (o `post_install` do `python` corre
  `python`). Agora as mesmas mudanças vão para a sessão dos scripts (`machinery::mirror`), antes do `post_install` e do
  `post_uninstall`.
- Erros do próprio ensaio: o `--global` passado letra a letra (uma lista de um só elemento desfeita pelo `if`), e o
  `app@versão` corrido depois de o Scoop ter removido o `git`.
- Os `.pyc`, os lançadores do `pip` e o `RECORD` levam a hora da instalação: a fotografia compara-os só pelo tamanho.

## 16. Nativo por omissão, com escolha do utilizador (0.3.0)

Pedido do utilizador a 2026-11-28: o `rscoop-cli` faz os mesmos comandos que o Scoop oficial, para se poder comparar o
desempenho, e cada um escolhe numa definição quais vão para o Scoop.

- Todos os comandos que o `rscoop-cli` sabe fazer são feitos por ele, também `install`, `update <app>`, `import`,
  `reset` e `uninstall` (o `RSCOOP_NATIVE=1` deixou de ser preciso). Continuam a ir para o Scoop os que ele não faz:
  `create`, `virustotal`, `shim alter`.
- **`rscoop_use_scoop`**, no `config.json` do Scoop (o Scoop guarda as chaves que não conhece, por isso tanto
  `sco config` como `scoop config` a escrevem): os comandos a entregar ao Scoop, numa lista ou num texto com vírgulas
  ou espaços — `sco config rscoop_use_scoop install,uninstall`. Vale para qualquer comando (`update` inteiro, `list`…).
- **`RSCOOP_NATIVE=0`** fica como interruptor de segurança: entrega ao Scoop tudo o que instala ou remove aplicações.
- Lançada como 0.3.0 a 2026-11-28 (bucket atualizado).

## 17. Tempos e cores (2026-11-28)

Medido em `C:\Users\Miguel\scoop` (360 aplicações), do mesmo `pwsh`, mediana de três, em ms, a saída formatada mas
não mostrada; `sco` é o 0.3.0 instalado pelo Scoop (passa pelo `shim.exe`):

| Comando | Scoop | sco | | Comando | Scoop | sco |
|---|---:|---:|---|---|---:|---:|
| `list` | 9 676 | 461 | | `status --local` | 24 385 | 572 |
| `shim list` | 38 657 | 1 065 | | `export` | 12 041 | 727 |
| `bucket list` | 2 068 | 422 | | `search ripgrep` | 2 093 | 765 |
| `info git` | 801 | 416 | | `depends git` | 328 | 137 |
| `cat git` | 296 | 138 | | `help` | 444 | 132 |
| `prefix git` | 185 | 134 | | `config` | 175 | 133 |
| `cache show` | 237 | 139 | | `which git` | 236 | 347 → 66 |

- **`which`** era o único mais lento: procurava `git` com uma consulta ao disco por pasta do `PATH` e por extensão (45 ×
  13 = 585). Agora faz uma procura com padrão por pasta (`FindFirstFileW` de `git*`): 292 → 66 ms sem o shim.
- **O shim do Scoop** custa uns 60 ms por comando (o `shim.exe` arranca o executável noutro processo): 137 ms pelo `sco`
  contra 74 ms diretos no `help`. A função do `rscoop-cli hook` chama o executável diretamente e não paga isto.
- **Índice** (`src/index.rs`, `%LOCALAPPDATA%\rscoop\index.db`, tabela `files_v1`: caminho, tamanho, mtime em ns,
  dados): o `search` guarda de cada manifesto dos buckets a versão e os programas do `bin` geral; o `list` guarda a
  versão do manifesto em `current` e os dados de `scoop-install.json` de cada aplicação. Só se volta a abrir o que mudou
  de tamanho ou de data; no Windows a listagem da pasta já traz os dois (`buckets::manifests_with_metadata`), e cada
  comando só carrega as linhas das suas pastas. Esquece os ficheiros que desapareceram (o `list` só sem filtro).
  `RSCOOP_INDEX=0` desliga-o. Medido sem o shim, mediana de sete, nos 5 010 manifestos e nas 367 aplicações:
  `search ripgrep` 800 → 150 ms, `list` 430 → 250 ms (com o índice desligado, 730 e 280: a pasta `deprecated` de
  cada bucket passou a ser lida uma vez e não uma por aplicação).
- **O `search` filtra como o Scoop:** o Scoop deixa de fora os manifestos cujo texto não corresponde à pesquisa
  (`$content -notmatch $query`) antes de ver os programas, e por isso `^rg$` não encontra nada. Como o índice não
  guarda o texto, só os poucos manifestos cujos programas correspondem são lidos outra vez para o confirmar.
- **Por fazer, se valer a pena:** o `info` gasta ~200 ms no `git log` do "Updated by".

**Cores:** a definição `rscoop_color_output` (`sco config rscoop_color_output true`) pinta as tabelas por coluna
(`cmd/paint.rs`: cabeçalhos a verde, nomes a ciano, a versão instalada a amarelo e a mais recente a verde, o que falhou
a vermelho, a origem a cinzento) e as mensagens (o começo de cada passo, o sucesso, os avisos a amarelo, os erros a
vermelho), só num terminal e nunca com `--json` nem `NO_COLOR` (`FORCE_COLOR` força-as). Na consola antiga do Windows
liga o modo de terminal virtual. Os números e os tamanhos das tabelas ficam alinhados à direita, as versões não.
Na 0.3.1 faltavam a ajuda (`help`, `--help`) e o relatório da verificação (`checkup` e sem comando), que vêm do
verificador antigo (`cli.rs`, `report.rs`): agora seguem a mesma regra (`cmd::colours`), com os erros a vermelho, os
avisos a amarelo, o nome de cada verificação a ciano e o resumo pela gravidade.

## 18. A cache SQLite do Scoop (2026-11-28)

Com `use_sqlite_cache` ligado, o `sco` entregava ao Scoop o `update`, o `update <app>` e o `install`, e o `search`
ignorava a cache. Agora mantém o `<raiz>\scoop.db` como o Scoop (`lib\database.ps1`), no crate (`rt_scoop::db`):

- **As linhas** (`Set-ScoopDB`): nome, descrição, versão, bucket (a pasta depois do último `buckets\`), o texto do
  manifesto, os programas do `bin` da arquitetura (sem pasta nem extensão; um par dá o alias), os nomes dos atalhos, as
  dependências e as sugestões, com os textos que o PowerShell do Scoop escreve. Comparadas com a `scoop.db` que o Scoop
  fez de 5 010 manifestos: as 4 875 com versão iguais campo a campo (teste `the_rows_scoop_makes`, `#[ignore]`, com
  `RT_SCOOP_ROOT` e `RT_SCOOP_DB` a apontar para uma cópia).
- **`update`** (`Sync-Bucket`): antes do `git pull` de cada bucket guarda o commit e depois lê
  `git diff --name-status`; os `.json` da pasta dos manifestos com `A` ou `M` voltam a entrar e os `D` saem
  (`Remove-ScoopDBItem`). Como no Scoop, um `R100` (mudança de nome) não conta e as versões antigas ficam.
  "Updating cache..." só quando alguma coisa mudou.
- **`bucket add`** põe os manifestos do bucket novo; **`bucket rm`** tira as linhas do bucket (antes não o faziam).
- **`search`** (`Find-ScoopDBItem`): `LIKE '%texto%'` no nome, nos programas e nos atalhos (não é uma expressão
  regular: `_` e `%` são caracteres quaisquer), a versão mais recente de cada aplicação e bucket, pela ordem do
  `Group-Object`. Igual ao `scoop search` em nove pesquisas, de 0 a 4 875 resultados. Lê a base só para ler.
- **`app@versão`** (`Find-HistoricalManifestInCache`): primeiro a linha dessa versão na base, depois o histórico do
  git.
- Continua no Scoop ligar a definição (`config use_sqlite_cache true`): descarrega as bibliotecas que o Scoop usa e
  faz a base toda.

**Comparação no Windows Sandbox:** cenário `sqlite`, com os buckets 30 commits atrás do commit fixado e um ramo local
nesse commit como origem, para o `update` trazer os mesmos commits nos dois lados (passo `0-synced`). A fotografia de
cada passo tem agora as linhas do `scoop.db` (`db`), lidas pelo código do próprio Scoop, e o ficheiro deixou de contar
pelo tamanho.

**Duas correções que o cenário `sqlite` mostrou:**

- **O código de saída dos comandos entregues ao Scoop.** O `scoop.ps1` corre o script do comando sem passar o `exit`
  dele: numa sessão do PowerShell o utilizador vê-o em `$LASTEXITCODE`, mas pelo `-File` o processo acabava sempre com
  0 (um `update` do Scoop que falhou dava 1 no Scoop e 0 no `sco`). Agora o `sco` corre `& 'scoop.ps1' …;
  exit $LASTEXITCODE` (`-EncodedCommand`, cada argumento entre plicas, as plicas tipográficas também dobradas em
  `hooks::quote`).
- **Um Scoop fixado não conta.** Com `hold_update_until` no futuro, o `Sync-Scoop` volta logo, e por isso um Scoop sem
  git (como o instalador o deixa) não precisa de ir para o Scoop: o `update` só olha para a pasta do Scoop se ela não
  estiver fixada. O passo `0-synced` do Sandbox fixa-o, porque o Scoop não consegue substituir a própria pasta enquanto
  corre.

Com a cache ligada, na instalação de 5 010 manifestos: `search ripgrep` 382 ms no Scoop e 162 ms no `sco`, `search
python` 378 e 131 ms (direto ao executável). O cenário `sqlite` do Sandbox ficou igual em tudo, com o `update` a
juntar 56 linhas ao `scoop.db` nos dois lados (4 209 → 4 265). Ainda: as cores do `git log` do `update` na consola
antiga do Windows (o modo de terminal virtual é ligado antes, como para as outras cores).

## 19. A ajuda de cada comando (2026-11-29)

O `sco <comando> -h` (`--help`, `/?`) e o `sco help <comando>` iam para o Scoop. Agora o `sco` lê a ajuda como o
`scoop help` a lê (`rt_scoop::help`): o script do comando (`libexec\scoop-<comando>.ps1` ou, para um alias,
`shims\scoop-<comando>.ps1`), a linha `# Usage:` e o bloco `# Help:` até à primeira linha que não começa por `#`, com o
`#`, um espaço e o `Help: ` tirados de cada linha (como no Scoop, numa linha `#` sozinha escrita só com `\n` o espaço
tirado é o fim da linha). Os comandos que só o `sco` tem (`outdated`, `size`…) mostram a ajuda dele; um shim antigo
com `$path = …` e um comando que não existe continuam no Scoop. Como no `scoop.ps1`, a ajuda ganha a qualquer outro
argumento: o `config -h` já não é a definição `-h`.

Comparado com o Scoop oficial na instalação do utilizador: os 28 comandos, nas três formas (`help X`, `X -h`,
`X --help`), iguais linha a linha; cerca de 75 ms no `sco` contra 345 ms no Scoop. Com `rscoop_color_output` (0.3.5),
o texto é o mesmo com as cores da ajuda do `sco` (`paint::help_line`): `Usage:`, `Options:` e `Settings` como
cabeçalhos, o que se escreve (opções, exemplos `scoop …`, nomes das definições) a ciano.

## 20. Tempos de todos os comandos e um só PowerShell por comando (2026-11-29)

**Os que só leem**, na instalação do utilizador (367 aplicações, 5 010 manifestos, cache SQLite ligada), numa sessão do
pwsh 7, mediana de três depois de uma de aquecimento (`scoop` é o `scoop.ps1` na sessão, `sco` o shim), em ms:

| Comando | Scoop | sco | | Comando | Scoop | sco |
|---|---:|---:|---|---|---:|---:|
| `list` | 10 205 | 380 | | `bucket list` | 2 200 | 539 |
| `list git` | 406 | 323 | | `bucket known` | 224 | 214 |
| `search ripgrep` | 327 | 273 | | `cache show` | 231 | 217 |
| `search python` | 315 | 279 | | `config` | 179 | 217 |
| `info git` | 876 | 580 | | `config <nome>` | 184 | 214 |
| `cat git` | 302 | 218 | | `export` | 12 513 | 697 |
| `status --local` | 26 368 | 710 | | `shim list` | 39 240 | 1 093 |
| `status` | 35 379 | 2 807 | | `shim info git` | 264 | 308 |
| `which git` | 237 | 236 | | `alias list` | 190 | 214 |
| `prefix git` | 204 | 214 | | `help` | 434 | 213 |
| `depends git` | 358 | 224 | | `help install`, `install -h` | 270, 250 | 214 |

Os ~210 ms do `sco` são o mínimo de arrancar o executável neste PC (~160 ms direto, ~70 ms o shim): nos comandos que o
Scoop já faz nesse tempo ficam iguais. O `checkup` não se compara (o do `sco` faz também todas as verificações da
instalação: 6 s). Um comando entregue ao Scoop (`sco scoop which git`) custa o do Scoop mais ~1 s: o `pwsh` que o `sco`
arranca, que o `scoop` numa sessão já tem.

**Os que escrevem**, no Windows Sandbox (cenário `bench`: o `default` e depois o passo `8-extras` com `hold`, `unhold`,
`config`, `alias`, `shim`, `download`, `cache rm`, `cleanup`, `bucket add|rm` e `update`; o `times.txt` de cada lado e
as linhas `time` do relatório). Iguais ao Scoop em tudo (72 comparações). A primeira medição mostrou o `sco` mais
lento a instalar e a remover: cada aplicação arrancava um PowerShell e carregava as 16 bibliotecas do Scoop
(~1,1 s neste PC com o pwsh, ~3 s no Sandbox), quando o Scoop corre todas na sua sessão. Agora
(`machinery::warm`, `take_kept`, `end_kept`) a sessão passa de uma aplicação para a seguinte do mesmo comando (como no
Scoop, o que um script deixa em `$global:` a seguinte encontra) e a primeira arranca enquanto os ficheiros vêm
(`Host::spawn`, que não espera pelo `ready`; uma que não chegou a ser usada é parada no fim). Teste
`the_apps_of_one_command_share_one_powershell`. Em ms:

| Comando | Scoop | sco antes | sco agora |
|---|---:|---:|---:|
| `install` de 9 aplicações | 6 458 | 36 185 | 8 417 |
| `update` de 4 aplicações `--force` | 3 346 | 13 220 | 3 962 |
| `reset *` | 2 080 | 277 | 373 |
| `uninstall` de 3 aplicações (com scripts) | 636 | 6 195 | 2 914 |
| `uninstall ditto --purge` | 146 | 100 | 114 |
| `import` (9 aplicações) | 17 196 | 54 130 | 15 473 |
| `install fzf@0.74.3` | 1 332 | 3 574 | 4 921 |
| `hold` / `unhold` | 111 / 43 | 21 / 20 | 22 / 24 |
| `config` pôr / tirar | 39 / 40 | 22 / 20 | 29 / 23 |
| `alias add` / `rm` | 66 / 56 | 19 / 19 | 25 / 23 |
| `shim add` / `rm` | 73 / 63 | 21 / 19 | 28 / 22 |
| `download` (na cache) / `cache rm` | 112 / 74 | 58 / 25 | 73 / 22 |
| `cleanup *` | 69 | 30 | 25 |
| `bucket add versions` (o `git clone`) / `rm` | 13 962 / 161 | 13 916 / 217 | 14 371 / 185 |
| `update` (os buckets) | 3 665 | 878 | 976 |

O que resta de diferença no `install` de uma aplicação e no `uninstall` é o arranque desse um PowerShell, que o
Scoop, a correr numa sessão aberta, não paga; os passos em que o `sco` não precisa dele ficam à frente.

## 21. Primeira execução e definições de desempenho (2026-11-29)

**Primeira execução contra as seguintes**, na instalação do utilizador (só leituras; ms). Scoop: uma sessão nova do
pwsh por comando, a primeira chamada e a média das duas seguintes nessa sessão. `sco`: a primeira com um
`LOCALAPPDATA` vazio (sem `index.db` nem `cache.db`), depois as seguintes.

| Comando | Scoop 1.ª | Scoop seguintes | sco 1.ª | sco seguintes |
|---|---:|---:|---:|---:|
| `list` | 13 824 | 14 879 | 630 | 378 |
| `search ripgrep` | 1 261 | 455 | 408 | 306 |
| `info git` | 1 645 | 1 185 | 743 | 804 |
| `cat git` | 1 483 | 621 | 401 | 302 |
| `status --local` | 29 818 | 28 988 | 804 | 759 |
| `which git` | 587 | 278 | 242 | 242 |
| `depends git` | 829 | 432 | 225 | 221 |
| `bucket list` | 3 026 | 2 470 | 562 | 580 |
| `cache show` | 656 | 350 | 281 | 251 |
| `config` | 509 | 262 | 238 | 272 |
| `export` | 15 935 | 13 368 | 801 | 648 |
| `shim list` | 44 025 | 41 758 | 1 268 | 1 350 |
| `shim info git` | 804 | 350 | 370 | 340 |
| `alias list` | 647 | 254 | 306 | 244 |
| `help install` | 685 | 366 | 312 | 269 |
| `checkup` | 655 | 322 | 27 721 | 6 548 |

O Scoop paga 300 a 800 ms na primeira chamada de cada sessão (o PowerShell lê os scripts). O `sco` quase não muda: o
índice faz-se na primeira vez sem se notar (`list` 630 → 378). A exceção é o `checkup`, que faz também as verificações
da instalação: sem a `cache.db` 27,7 s, com ela 6,5 s. Medidas uma a uma (`--checks X --no-cache` / com cache):
`configs` 10,1 / 4,4 s (os ficheiros de configuração de todas as aplicações, já em vários fios), `current` 2,1 / 1,7,
`persist` 2,0 / 1,5, `regfiles` 2,0 / 1,4, `install` 1,6 / 1,2, `shims` 1,3 / 0,7, as outras abaixo de 0,7 s.

**As definições de desempenho do Scoop** (cenário `tweaks` do Sandbox: `aria2`, `7zip` e `lessmsi` instalados; três
conjuntos, cada um com uma cache nova e vazia — `plain`: `aria2-enabled false`; `aria2`: o aria2 com os valores por
omissão; `tuned`: `aria2-max-connection-per-server 16`, `aria2-split 16`, `aria2-min-split-size 2M`,
`aria2-warning-enabled false`, `use_sqlite_cache`, `use_external_7zip`, `use_lessmsi` e `use_git_history false`).
Aplicações: nodejs (`.7z`), cmake e gh (`.zip`), meson (`.msi`) e vscode (`.7z`, 130 MB). O `sco` já seguia todas
estas definições (o aria2 pelos mesmos argumentos; a extração e o `lessmsi` no código do Scoop). Em ms, Scoop / `sco`:

| Passo | plain | aria2 | tuned |
|---|---:|---:|---:|
| `download` (5 aplicações, da Internet) | 14 095 / 14 333 | 17 189 / 16 158 | 14 811 / 14 758 |
| `install` (5 aplicações, da cache) | 38 251 / 40 263 | 36 945 / 39 249 | 44 851 / 40 364 |
| `install fzf@0.74.3` | 1 889 / 5 593 | 2 143 / 5 694 | 2 966 / 8 685 |
| `uninstall` (6 aplicações) | 4 176 / 5 855 | 5 088 / 6 432 | 4 567 / 6 205 |
| `search python` 1.ª → seguintes | 840→702 / 145→49 | 1 199→994 / 122→121 | 493→98 / 100→79 |
| `status --local` 1.ª → seguintes | 256→154 / 56→31 | 366→222 / 34→33 | 197→284 / 76→60 |
| `export` 1.ª → seguintes | 633→634 / 138→192 | 712→631 / 97→136 | 645→647 / 147→192 |

- **aria2:** nos dois o descarregamento fica igual (a rede do Sandbox e os servidores mandam; 16 ligações não
  mudaram nada aqui). Sem aria2 o `sco` já descarrega vários ficheiros ao mesmo tempo.
- **`use_external_7zip`, `use_lessmsi`:** a extração é a mesma nos dois (o código do Scoop); o `install` das 5
  aplicações fica a ±2 s do Scoop, o tempo é o do 7-Zip a extrair o vscode.
- **`use_sqlite_cache`:** só o `search` muda: no Scoop, de ~800 ms para ~100 ms depois da primeira; o `sco` já estava
  abaixo dos dois.
- **`use_git_history false`:** o `app@versão` passa a ser feito pelo `autoupdate`, que é do Scoop: o `sco` entrega-lhe o
  comando e paga um PowerShell e o Scoop inteiros (8,7 s contra 3,0 s). Com o histórico (por omissão), o `sco` faz-o e
  a diferença é o arranque do PowerShell para extrair um `.zip` pequeno.

Daqui saíram três correções: o PowerShell da extração arranca antes dos descarregamentos de todo o comando (`install`,
`update`), e no `uninstall` logo no início se alguma aplicação tem scripts (`uninstall` de 6 aplicações: 8,2 → 5,9 s);
e o `app@versão` entregue ao Scoop já não escreve duas vezes "Resolving historical manifest" (e o aviso de bucket sem
git é só o do Scoop).

**`checkup` e `checkup full` (0.3.6, pedido do utilizador).** O `sco checkup` passa a escrever o que o
`scoop checkup` escreve (`checkup::scoop_lines`: os mesmos testes, pela mesma ordem, com as mesmas linhas `WARN`,
`INFO`, `ERROR`, as indicações e o resumo "Found N potential problems." / "No problems identified!", e sai com 0 como
o do Scoop): 0,3 s em vez de 6,5 s. O que fazia até aqui (os testes do Scoop e depois as verificações do rscoop-cli,
com as opções delas) é o `sco checkup full [opções]`; só opções (`sco checkup --checks current`) continuam a ser o
completo, como antes. O `sco checkup -h` mostra a ajuda do Scoop e uma linha sobre o `full`.

## 22. Tempos da 0.3.6 (2026-11-29)

As tabelas completas estão no README do rscoop-cli (secção "Tempos"): todos os comandos, Scoop / `sco` / `sco` com
cores, com as definições por omissão e com as de desempenho (§21). Como se mediram:

- **Os que só leem**, na instalação do utilizador: cada conjunto de definições numa cópia do `config.json`
  (`XDG_CONFIG_HOME`, que o Scoop e o `sco` leem); o `sco` 0.3.6 por uma cópia do shim do Scoop (`kiennq`) que aponta
  para o executável compilado, sem tocar na instalação; cores com `FORCE_COLOR`, sem com `NO_COLOR`.
- **Os que escrevem**, no Windows Sandbox: cenários `bench` e `benchtuned` (o mesmo com `aria2`, `7zip` e `lessmsi`
  instalados e as definições de desempenho), cada um com `-Side all`: o Scoop, o `sco` e o `sco` com cores
  (`rscoop-color`: `rscoop_color_output` e `FORCE_COLOR`; só os tempos). As 144 comparações iguais, todos os
  códigos 0.

O que se tira: as cores não custam nada que se meça (±30 ms, dentro do ruído); as definições de desempenho só mudam
o `search` do Scoop (2,4 s → 0,32 s com o SQLite) e o `app@versão` (pior sem o histórico do git, nos dois); os
comandos que leem ficam 1,5 a 70 vezes mais rápidos no `sco`, os pequenos que escrevem 2 a 5 vezes, e o `install`,
o `update <app>` e o `uninstall` com scripts ficam 1 a 2 s atrás (o arranque do PowerShell, §20).

## 23. Os mais lentos e os entregues ao Scoop (2026-11-29)

Pedido do utilizador: porque demoram mais o `status`, `outdated`, `leaves`, `uses`, `size`, o `sco scoop which git`,
o `install`, `uninstall`, `update`, `import` e o `bucket add`, e mostrar também o que vai para o Scoop.

- **`outdated`, `leaves`, `uses`, `size`, `bucket unused`** (só do `sco`) liam as aplicações uma a uma; o `status`
  já as lia em vários fios. Agora também (`checks::parallel`, a mesma ordem), e o `size` soma pelo que a listagem da
  pasta já traz (`DirEntry::metadata`, sem abrir cada ficheiro; as ligações continuam de fora). Saída igual byte a
  byte à de antes. Na instalação do utilizador: `outdated` 2 042 → 638 ms, `leaves` 1 588 → 475, `uses 7zip`
  1 132 → 386, `size git` 3 400 → 544, `size` de todas 62,5 → 9,6 s, `bucket unused` 818 → 314.
- **`status`**: o tempo é o dos `git fetch` (cerca de 1,1 s cada contacto com o GitHub, mesmo um `ls-remote`), todos
  ao mesmo tempo; para dar o mesmo que o Scoop (as referências remotas atualizadas) tem de ser o `fetch`.
- **Entregue ao Scoop** (`sco scoop which git`, 1,1 s contra 0,2 s): o arranque do pwsh e do `scoop.ps1` (~0,9 s), que
  o `scoop` escrito numa sessão já tem. O `sco` não lê a saída do Scoop (a consola é a do utilizador), por isso as
  cores não mudam nada aí (1 138 / 1 161 ms).
- **`install`, `update <app>`, `uninstall`, `import`**: o arranque do PowerShell da extração e dos scripts (§20).
- **`bucket add versions`**: o `git clone` do bucket, igual nos dois; um clone parcial seria mais rápido mas tiraria
  o histórico de que o `app@versão` precisa.

**O que custa entregar** (cenário `benchscoop`: o `bench` com `rscoop_use_scoop` =
`install,update,uninstall,import,reset`, só do lado do `sco`; o Scoop é o do `bench`), em ms: `install` 7 256 →
12 764, `update --force` 2 912 → 6 658, `reset *` 2 325 → 6 044, `uninstall` 746 → 3 637, `uninstall --purge`
188 → 4 348, `import` 18 279 → 20 408, `install fzf@0.74.3` 1 385 → 5 239, `update` 4 046 → 6 074: 3 a 4 s por
comando no Sandbox (o PowerShell 5.1 e o Defender), cerca de 1 s num PC. As tabelas do README marcam o que vai para
o Scoop e têm a lista completa.

## 24. A extração com o 7-Zip sem PowerShell (2026-11-29)

O `Invoke-Extraction` passa a ser feito no `sco` (`cmd/extract.rs`) para tudo o que o Scoop dá ao 7-Zip
(`Expand-7zipArchive`): os `.zip` quando o 7-Zip está instalado (ou `use_external_7zip` com um `7z` no `PATH`) e os
nomes do `Test-7zipRequirement` (`.7z`, `.tar.*`, `.gz`, `.xz`, `.zst`, `.iso`, `.001`, `.rar`…). O mesmo `7z.exe`
(`Get-HelperPath 7zip`, ou o do `PATH`), os mesmos argumentos (`x <ficheiro> -o<destino> -xr!*.nsis -y`, mais
`-ir!<extract_dir>\*` fora dos `.tar`), divididos como o `Invoke-ExternalCommand` os divide, a saída em `7zip.log`, o
`.tar` de dentro (pelo `7z l` e o `[^ ]*tar$` do registo), o `extract_dir` pelo mesmo `robocopy /e /move` do `movedir`
(e a espera por ele), a pasta de cima vazia tirada, o registo e o arquivo apagados (as partes `.001` e os RAR
divididos como o Scoop), o `extract_to`, e "Extracting <nome>... Done." com o `url_remote_filename`. Ficam no código
do Scoop: um `.zip` sem 7-Zip (`Expand-ZipArchive`, o `.NET`), o `.msi`, o Inno Setup e um 7-Zip que não se encontra.
Quando o 7-Zip, o `7z l` ou o `robocopy` falham, as mensagens são as do próprio Scoop (`error`, `abort`,
`new_issue_msg`, o `throw` do `movedir`), na sessão dos scripts.

E os scripts só quando existem: o `pre_install`, o `post_install` e o `Invoke-Installer` (com `file`, `args` ou
`script`), e no `update` o `pre_uninstall`, o desinstalador e o `post_uninstall` da versão velha (as funções do Scoop
não fazem nada sem eles); o `$dir` depois do `current` fica para quando a sessão arrancar (`Scripts::set`). Uma
aplicação sem scripts instala-se e atualiza-se sem nenhum PowerShell, e o `warm` só o arranca antes dos
descarregamentos quando alguma aplicação vai precisar dele (`install::needs_session`). Testes:
`archives_are_extracted_here_as_scoops_7zip_would` (o 7-Zip verdadeiro, quando o PC o tem: um `.zip` com
`extract_dir`, um `.tar.gz` com `extract_to`, e nenhum PowerShell arrancado).

**Windows Sandbox**: os cenários `default`, `global`, `settings`, `heavy`, `sqlite`, `bench` e `benchtuned`, os dois
lados: 441 comparações iguais, todos os códigos 0. Tempos (ms, Scoop / `sco`):

| Passo | Scoop | sco |
|---|---:|---:|
| `install fzf@0.74.3` (um `.zip`, sem scripts; `default`) | 2 193 | 1 170 |
| `install fzf@0.74.3` (`sqlite`) | 1 532 | 1 241 |
| `install` de 9 aplicações (`default`) | 7 587 | 8 219 |
| `install python vscode windows-terminal` (`heavy`) | 67 369 | 66 274 |
| `import` (`heavy`) | 77 350 | 60 234 |
| `import` (`global`) | 16 215 | 13 972 |
| `update jq gsudo notepadplusplus everything --force` (`default`) | 3 041 | 3 845 |
| `install jq gsudo notepadplusplus` (`sqlite`) | 1 441 | 3 976 |

Uma aplicação sem scripts já fica à frente do Scoop. O que resta nos comandos de várias aplicações é o arranque de
um PowerShell para as que têm scripts (o notepadplusplus, o everything e o posh-git têm), cerca de 3 s no Sandbox.

## 25. `bucket add-fast` (2026-11-29)

Pedido do utilizador: um `bucket add` que não traga o repositório todo (o `rust-tools` tem o bucket numa pasta
pequena entre muito código; o `extras` e o `versions` têm históricos enormes), mantendo o `scoop bucket add` igual.
Medido antes de escolher (clones do GitHub, este PC):

| Repositório | `clone` (o do Scoop) | `--filter=blob:none --sparse` + `bucket` | `--depth 1` |
|---|---|---|---|
| `rust-tools` | 4,0 s, 13,8 MB | 4,3 s, 0,7 MB | 3,7 s, 11,6 MB |
| `versions` | 19,0 s, 63,1 MB | 19,5 s, 49,1 MB | 3,1 s, 1,7 MB |
| `extras` | 30,3 s, 94,4 MB | — | 7,1 s, 5,4 MB |

O clone parcial só poupa disco: os commits e as árvores do histórico, que vêm na mesma, são o que demora. O que poupa
tempo é o clone raso. Por isso o `sco bucket add-fast <nome> [repo]` (`bucket::add_fast`) faz as mesmas verificações
do `bucket add` (nome, bucket conhecido, repositório repetido, `ls-remote`), clona com `--depth 1`, põe as manifestas
no `scoop.db` quando a cache SQLite está ligada e diz que só veio o último commit. Medido pelo `sco` (com o
`ls-remote`): `versions` 4,3 s contra 20,9 s, `extras` 8,5 s contra 33,2 s.

O histórico vem quando é preciso: o `app@versão` (`versions::from_git`), se a versão não é a do último commit e o
bucket é raso (`.git\shallow`), faz primeiro `git fetch --unshallow` ("Fetching the history of the 'x' bucket…"), e a
partir daí o bucket é um clone igual ao do Scoop. O `update`, o `status` e a cache SQLite funcionam num bucket raso
como em qualquer outro (o `git pull` traz os commits novos). O que muda para o Scoop: enquanto o bucket é raso, o
`scoop install app@versão` do próprio Scoop não encontra lá versões antigas e recorre ao `autoupdate`. Teste:
`add_fast_clones_the_last_commit_and_the_history_comes_when_needed` (clone raso, `update`, a versão do último commit
sem histórico, uma antiga com ele). O `sco bucket -h` mostra a ajuda do Scoop e uma linha sobre o `add-fast`.

## 26. Tempos da 0.3.7 (2026-11-29)

As tabelas do README foram medidas de novo com a 0.3.7, como as da 0.3.6 (§22): os comandos que só leem na instalação
do utilizador, os que escrevem nos cenários `bench` e `benchtuned` (`-Side all`) e o custo de entregar ao Scoop no
`benchscoop`. 144 comparações iguais, todos os códigos 0 (uma Sandbox falhou a meio por não resolver
`raw.githubusercontent.com` e foi corrida outra vez com os mesmos commits). O que mudou desde a 0.3.6: o
`install fzf@0.74.3` (um `.zip` sem scripts) passou a 1,3 s contra 1,5 s do Scoop (antes 4,2 s), porque já não
arranca PowerShell; os comandos só do `sco` (`outdated`, `leaves`, `uses`, `size`, `bucket unused`) ficaram 2,5 a 5
vezes mais rápidos (§23). Este PC estava cerca de 10 % mais lento nesta medição (o Scoop também: `list` 13,7 s contra
11,0 s), por isso compara-se cada linha, não as duas tabelas.

## 27. O hook corre o Scoop na sessão (2026-11-29)

Pedido do utilizador: o `sco scoop which git` (1 292 ms contra 259) e o `uninstall` com scripts (3 490 contra 775).
Os dois são o mesmo custo: o `sco` é um programa à parte e não corre nada na sessão de quem o chama, por isso uma
entrega ao Scoop e os scripts de uma aplicação precisam de um PowerShell novo (~1 s num PC, ~2,7 s no Sandbox), que o
`scoop` escrito numa sessão já tem.

O `rscoop-cli hook` define agora as funções `scoop` e `sco` (no PowerShell uma função vem antes do `sco.exe`). Põem
`RSCOOP_HOOK=1` e correm o rscoop-cli; quando ele entregaria o comando ao Scoop sai com o código 98
(`delegate::IN_SESSION`) sem fazer nada, e a função corre o `scoop.ps1` da instalação na sessão, com os mesmos
argumentos (sem o `scoop` de `sco scoop …`). Com o hook (`delegate::in_session`), o `install`, o `update <app>`, o
`uninstall` e o `import` vão inteiros para o Scoop na sessão quando uma aplicação do comando precisaria do
PowerShell (`install::needs_session`, `update_apps::needs_session_to_update`, `uninstall::has_scripts`), antes de
escreverem ou mudarem alguma coisa: aí o Scoop, já carregado, é mais rápido; os comandos sem scripts continuam no
`sco`. Dentro do `import`, o `install` de cada aplicação corre como parte dele (`delegate::nested`): o que tiver de ir
para o Scoop vai num PowerShell novo, porque a função voltaria a correr o `import` todo (a primeira medição mostrou
isso: as aplicações com scripts ficavam por instalar). Com `--root` não há hook (a função não o passaria ao Scoop).

Teste `from_the_hook_scoop_runs_in_the_session_what_needs_powershell`. No Windows Sandbox, um lado `rscoop-hook`
(`-Side rscoop-hook`: a função do hook com outro nome, para os `scoop` do próprio `inside.ps1` continuarem do
Scoop): cenário `bench`, a instalação igual à do Scoop nos 8 passos, todos os códigos 0. Em ms, Scoop / `sco` /
`sco` com hook: `install` de 9 aplicações 8 082 / 9 346 / 6 699; `update --force` 3 193 / 4 221 / 2 185; `reset *`
2 520 / 337 / 263; `uninstall` com scripts 775 / 3 490 / 662; `import` 20 301 / 19 906 / 12 573;
`install fzf@0.74.3` 1 534 / 1 324 / 881; `bucket add versions` 16 367 / 16 379 / 13 397; `update` 4 487 / 967 / 840.
Numa sessão deste PC: `sco scoop which git` 313 ms (sem hook 1 050, o Scoop 240), `sco which git` 64 ms (pelo shim 151).

No Windows PowerShell 5.1 o hook é o mesmo (o lado `rscoop-hook` do Sandbox já corre nele; cada edição tem o seu
perfil). No cmd, no Git Bash e noutros terminais não há funções, mas aí o `scoop` é o `scoop.cmd`, que arranca um
PowerShell em cada comando: uma entrega do `sco` custa o mesmo, e o resto é muito mais rápido. O README (secção do
hook) tem os tempos dos comandos que leem no pwsh 7, no 5.1 (Scoop / `sco` pelo shim / `sco` pela função) e no cmd.

## 28. Continuar depois de uma falha e manutenção agendada (2026-12-02)

Pedidos do utilizador, depois de usar o `sco` uns dias.

**Uma aplicação que falha não pára as outras.** No Scoop, um `install`, `update` (`update *` incluído) ou `uninstall`
de várias aplicações acaba na primeira que falha (um hash errado chama o `abort`), e num `update *` a que falhou passa
a ser a primeira, por isso o comando volta a falhar logo. O `sco` agora continua (`install::run`, `update_apps::run`,
`uninstall::run`; o `import` já continuava): guarda as que falharam, salta no `install` as que precisam de uma delas
("Skipping 'x': it needs 'y', which failed."), e diz no fim quais ficaram por fazer, com o código 1
(`machinery::failed_at_end`). Cada aplicação que falha é desfeita como antes (a instalação volta atrás, o `update` repõe
a versão velha). `rscoop_stop_on_error true` repõe o comportamento do Scoop. Com o hook, um comando de várias
aplicações deixa de ir inteiro para o Scoop por causa dos scripts (o Scoop pararia na primeira): fica no `sco`, que paga
um PowerShell para as que têm scripts; com uma só aplicação (ou `rscoop_stop_on_error`) vai como antes. Teste
`an_app_that_fails_does_not_stop_the_others`.

**`sco schedule`** (`cmd/schedule.rs`, só do rscoop-cli): uma tarefa do utilizador no Agendador de Tarefas,
"rscoop-cli maintenance", criada por `schtasks /create /xml` (XML em UTF-16: `CalendarTrigger` diário, semanal ou
mensal; `InteractiveToken`, `LeastPrivilege`, sem administrador; `StartWhenAvailable`, `RunOnlyIfNetworkAvailable`,
`IgnoreNew`, 4 h no máximo). A ação é `conhost.exe --headless "<rscoop-cli.exe>" schedule run --tasks … --log`: sem
janela, e com o caminho de `current`, por isso continua certa depois de um `scoop update rscoop-cli`. `schedule run`
corre cada passo como um rscoop-cli à parte (um que falhe não impede os outros), com a saída num registo novo em
`%LOCALAPPDATA%\rscoop\schedule` (os 20 últimos): `update` (`update` e `update *`), `cleanup` (`cleanup * -k`),
`backup` (`export -c` em `%LOCALAPPDATA%\rscoop\backups`, os 10 últimos) e `checkup` (`checkup full`; o código 1 dele é
"há problemas", não uma falha). `schedule show` lê a tarefa (`/query /xml` para o plano, `/fo csv /v` para a próxima e
a última execução e o resultado: as colunas têm a mesma ordem em todas as línguas). Por omissão: semanal, ao domingo
às 01:00, `update,cleanup,backup`. Os dias aceitam-se em inglês, português ou espanhol (`sun`, `dom`, `domingo`…).
Testado no Windows Sandbox (`target\sandbox\share\schedule-test.ps1`): a tarefa criada sem administrador, corrida pelo
Agendador sem janela, os quatro passos feitos com o registo e a cópia, a tarefa removida.

**PowerShell com a saída num ficheiro.** O teste mostrou que o Windows PowerShell 5.1, com a saída redirecionada e
`-EncodedCommand`, escreve o que o Scoop diz em CLIXML (`#< CLIXML`). As entregas ao Scoop e a sessão dos scripts
levam agora `-OutputFormat Text`.

**`update *` com instalações falhadas** (2026-12-02, mostrado pelo utilizador). O `sco update *` continuava a ir inteiro
para o Scoop (que pára no primeiro erro) quando havia uma instalação falhada na instalação (sem os dados de instalação:
o utilizador tinha seis): a regra "uma aplicação que só o Scoop sabe tratar entrega o comando todo" valia também para
o `*`. O Scoop, no `update *`, salta as instalações falhadas (para ele não estão instaladas); agora o `sco` também, e as
aplicações instaladas de um endereço vão para o Scoop uma a uma, depois das outras (`delegate::nested`, com as mesmas
opções). Com nomes dados (`update x`) fica como estava. Teste
`update_all_passes_over_a_failed_install_and_hands_over_only_apps_from_an_address`.

## 29. `sco repair` (2026-12-02)

Pedido do utilizador: o `status` mostrava aplicações com `Install failed, Manifest removed` e outras por atualizar
(um ficheiro em uso, uma soma errada), e não havia comando que as corrigisse. `cmd/repair.rs`, só do rscoop-cli (o
nome não é `--fix`, que é a correção de caminhos de uma raiz antiga, nem `status --fix`, que o Scoop não conhece
quando o `status` lhe é entregue).

- Primeiro o `update` dos buckets (como o `install`; `-u` salta-o): uma soma errada corrige-se quase sempre aí.
- Os problemas são os do `status` (`apps::status` em paralelo, sem perguntar aos remotos), numa tabela com o que se
  vai fazer; `-n` fica por aí.
- `Install failed`: se ainda há uma versão com dados, `reset` (o `ensure_none_failed` do Scoop faz o mesmo antes de
  instalar). Senão, ou se não chegar, `uninstall` (sem `--purge`) e `install`, até `TRIES` = 3 vezes. A origem vem
  dos dados da última versão que os tenha (bucket, se ainda tiver o manifesto, ou endereço), senão do nome
  (`resolve`). `Install failed, Manifest removed` é só isto: sem dados de instalação, o `status` não sabe o bucket.
- Depois das tentativas: o `install` do `sco` desfaz uma instalação que falha, por isso a aplicação costuma ficar
  desinstalada (consistente): diz-se, com os dados persistentes que ficaram e o comando para a instalar. Se a pasta
  fica estragada (sem manifesto em lado nenhum, ou um `install` entregue ao Scoop), pergunta se a remove: `-y` remove,
  `-k` mantém, sem consola mantém.
- Dependências em falta: `install`. Atualizações (não retidas): `update` uma vez (repetir descarregaria de novo uma
  soma que continua errada); se deixar a aplicação estragada, passa pela reparação acima; se a aplicação está a correr,
  diz para a fechar.
- Cada passo é o comando do `sco` (`delegate::nested`), ou o do Scoop se o utilizador lho entrega
  (`rscoop_use_scoop`, `RSCOOP_NATIVE=0`).
- O resumo no fim (reparadas, removidas, já não instaladas, não atualizadas, continuam estragadas, ficam como estão)
  e o código 1 se ficar alguma coisa.

Teste `repair_installs_failed_apps_again_updates_and_removes_only_when_told`. No Windows Sandbox, o cenário `default`
tem o passo `9-repaired`: o `jq` sem `current` nem `install.json`, o `gsudo` sem `current` e o `fzf@0.74.3` do passo 7
desatualizado; o `repair --keep` comparado com o que o Scoop faria (`install jq gsudo`, `update fzf`).
## 30. A ajuda do `sco` (2026-12-02)

Pedido do utilizador: a ajuda do `sco` ainda era a da verificação do início. Agora `sco`, `sco -h` e `sco help`
(`cmd/help.rs`) mostram a lista do `scoop help` (`print_summaries`: os `scoop-*.ps1` do `libexec` e das shims, com o
`# Summary:`), com a coluna "Run by": `sco`, `Scoop` (os que o `sco` não faz, os aliases, os de `rscoop_use_scoop` e,
com `RSCOOP_NATIVE=0`, os que instalam ou removem) ou `sco` menos uma parte (`shim alter`, `uninstall scoop`,
`update <app>` com `RSCOOP_NATIVE=0`). Depois os comandos que só o rscoop-cli tem, as definições (aria2 instalado e
ligado, o 7-Zip que a extração usa, `use_sqlite_cache`, `use_lessmsi`, `rscoop_use_scoop`, `rscoop_stop_on_error`,
cores, `RSCOOP_NATIVE`) e as opções. Sem Scoop na instalação, a lista é a do rscoop-cli. `rscoop-cli` sem argumentos
mostra a ajuda, como o `scoop`; a verificação fica no `checkup full` (e nas opções dela, sem comando), e o
`checkup full --help` mostra só a ajuda dela. Testes `the_help_lists_scoops_commands_who_runs_them_and_the_settings` e
`the_line_without_a_command_is_for_the_checker`.
## 31. O passo `repair` do `schedule` (2026-12-02)

`sco schedule add --tasks update,repair,…`: o passo corre `repair -k` (nunca pergunta nem remove uma pasta estragada;
`-u` quando o passo `update` já atualizou os buckets na mesma execução), logo depois do `update`
(`schedule::step_commands`). Fica fora dos passos por omissão, porque uma instalação falhada que não se consiga
instalar de novo acaba desinstalada (como no `repair`), sem ninguém ver. O código 1 do `repair` ("ficou alguma coisa")
é, como o do `checkup full`, o relatório do passo e não uma falha. Ensaiado no Windows Sandbox
(`target\sandbox\share\schedule-test.ps1`): o `jq` sem `current`, a tarefa corrida pelo Agendador, o `jq` reposto.
O ensaio mostrou outra vez CLIXML no registo: o `update` entregue ao Scoop, com a saída num ficheiro, escrevia o
`Write-Host` e o progresso em CLIXML no stderr, com `-OutputFormat Text` ou sem ele. Agora `delegate::run`, com o
Windows PowerShell e a saída fora de uma consola, corre `$ProgressPreference = 'SilentlyContinue'; & scoop.ps1 … *>&1 |
Out-Host`: tudo vai para a saída, em texto (com o `pwsh` 7 ou numa consola fica como estava).
## 32. Comparação com o Scoop no CI (2026-12-02)

`.github/workflows/scoop-compat.yml` faz a comparação diferencial do §12 em runners do GitHub, em vez do Windows
Sandbox: aos domingos (para ver um Scoop novo ou mudanças nos buckets), nos pushes ao `master` que mexem no
`apps/rscoop-cli` ou no `crates/rt-scoop`, e à mão. `build` compila o rscoop-cli e fixa os commits do `main` e do
`extras` (`pins.json`, por `git ls-remote`); `side` corre cada cenário (`default`, `global`, `settings`, `heavy`,
`sqlite`) e cada lado num runner novo, com o Scoop mais recente do `get.scoop.sh`, por
`sandbox.ps1 -OnRunner` (os passos do `inside.ps1` no próprio runner, pelo Windows PowerShell; recusa correr fora do
GitHub Actions, porque instala o Scoop em `C:\scoop`); `compare` junta os resultados, corre `sandbox.ps1 -CompareOnly`
e falha se houver diferenças, com o relatório no resumo da execução e nos artefactos.
Primeira execução (2026-12-03): os lados correram todos, mas dois runners não são iguais (versão da imagem, processador,
aplicações AppX, ícones de notificação com nomes ao acaso), e a comparação das máquinas inteiras dava centenas de
diferenças que nada tinham a ver com o Scoop. Agora cada lado guarda `base.json` logo depois de instalar o Scoop, e
compara-se o que cada lado mudou desde aí (`Get-Change`; sem `base.json`, como nos resultados antigos do Sandbox, a
comparação é a de antes); o `snapshot.ps1` deixa as chaves `NotifyIconGeneratedAumid_*`; e o `-OnRunner` tira o
PowerShell 7 do `PATH`, como no Sandbox: o runner tem-no, e o rscoop-cli corria nele os scripts das manifestas, que o
Scoop corria no Windows PowerShell da sessão (era a causa do `install-context.reg` do `everything` com 2 bytes a menos: confirmado na execução seguinte). Nessa execução ficou só a chave `Run` do utilizador, vazia, criada pelo Windows do runner a meio da sessão de um dos lados: o `snapshot.ps1` já não regista as próprias chaves-raiz, só o que está nelas.

## 33. `update --restart`, a ajuda pelo hook e o `schedule` diário (2026-12-05)

Pedido do utilizador depois de rever o rscoop-cli:

- **`sco -h` com o hook.** As funções `scoop`/`sco` do `hook` mandavam qualquer primeiro argumento começado por `-`
  para `rscoop-cli scoop …` (o Scoop), por isso `sco -h`/`--help` mostravam a ajuda do Scoop. Agora `-h`, `--help` e
  `/?` vão para `rscoop-cli help`, como o `sco` sozinho. Fora do hook (o shim) já estava certo.
- **`update -r`/`--restart`** (só do rscoop-cli; o pedido era `--force`, mas o `-f`/`--force` do Scoop já quer dizer
  reinstalar a mesma versão: `update * --force` reinstalaria tudo). `cmd/restart.rs`: depois de a versão nova estar na
  cache, `close_app` fecha o que corre da pasta da aplicação (`System::close`: WM_CLOSE às janelas, 10 s, e depois
  termina os que já não mostram uma janela ativa; um que a mostre está a perguntar alguma coisa e fica, e a aplicação não
  é atualizada) e, no fim (com sucesso ou com a versão antiga reposta), `start_again` lança de novo os processos de
  topo (cujo pai não é da aplicação) com janela (subsistema 2), uma vez por linha de comandos, com a pasta da versão
  trocada por `current` (`to_current`). `rt_scoop::procs`: linha de comandos por `NtQueryInformationProcess` (classe
  60), pasta de trabalho pelo PEB (64 bits), lançamento com `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` (o pai original, ou
  o Explorador: herda o trabalho, a prioridade e o token dele, e não a prioridade baixa da tarefa agendada) e o ambiente
  de `CreateEnvironmentBlock` (o `PATH` novo). Os programas de consola são fechados e não voltam (pertencem a um
  terminal ou a outro programa). O que vai inteiro para o Scoop (aplicações de um endereço, o hook com scripts) é
  rodeado do mesmo fechar e lançar; com proxy, o `--restart` é ignorado.
- **`schedule`**: por omissão todos os dias às 01:00, e o passo `update` corre `update * --restart` (`--no-restart` na
  `schedule add` tira-o; a tarefa guarda `--restart` nos argumentos do `schedule run`). As tarefas antigas ficam como
  estavam até novo `schedule add`.

Verificado: testes com o `FakeSystem` (`update_restart_closes_the_running_app_and_starts_it_again_from_current`) e, no
Windows real, `rt_scoop::procs` (um `ping` lido, fechado e lançado; o Bloco de Notas lançado como filho do Explorador e
fechado pela janela, teste `--ignored`). Não verificado: um `update --restart` na instalação verdadeira e a pergunta
"gravar?" de um programa real.

Depois, no mesmo dia (`sco update * -r` do utilizador, com o ChatGPT e o Claude abertos): as janelas principais não
fecharam em 10 s, mas os auxiliares sem janela (renderizadores, `codex`, `node_repl`) foram terminados, e o ChatGPT foi
lançado de novo com o antigo ainda aberto. Corrigido: o `close` é tudo ou nada (uma janela que fica, ou um processo que
não se pode terminar, deixa todos como estão), só se lança de novo o que terminou (`Again::id`) e o "não lançado de
novo" só fala dos que fecharam. Teste `--ignored` `nothing_is_ended_when_one_asks_something` (Bloco de Notas com texto
por gravar e um `ping`: nenhum terminado). O peazip (um `pea.exe` a calcular uma soma) e o uv (servidores MCP de outras
aplicações, não lançados de novo) foram atualizados.

Ainda no mesmo dia: a função `sco` do hook era `scoop @args`, por isso `sco --version` (e as opções da verificação,
`sco --fix`) iam para o Scoop. Agora `sco` passa a linha ao rscoop-cli tal e qual, como o shim; só a `scoop` manda
as opções para o Scoop.
