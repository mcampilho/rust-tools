# rscoop-cli

Ferramenta de linha de comandos (sem janela) que verifica uma instalação do Scoop e, com `--fix`, corrige o que
aponta para uma raiz antiga. É o port em Rust de `E:\Projects\AI\Claude\scoop-check` (Python): mesmas verificações,
códigos de problema, opções e relatório; a versão Python serve de referência para comparar resultados
(`--json` de ambas).

## Comandos do Scoop (desde 2026-11-27)

Plano, fases e o que cada uma deixou em `docs/rscoop.pt.md`. O Scoop oficial é a especificação (clone em
`E:\Projects\Git\Categories\System\scoop\Apps\scoop`, v0.6.0, commit e6aa3b36). Feitas as fases 0 a 4; a 5 (extras: `cmd/extras.rs`, `download::prefetch`) em curso.
Comparação diferencial no Windows Sandbox: `sandbox/` (`docs/rscoop.pt.md` §12).

- `cmd/` — `mod.rs` (linha de comandos, `is_native`, ajuda: a de cada comando do Scoop lida do script por
  `rt_scoop::help`, como o `scoop help`), um módulo por assunto e `delegate.rs`, que corre o
  `scoop.ps1` da instalação para tudo o resto. O que instala ou remove aplicações só passa a nativo quando passar os
  testes de compatibilidade do plano (fases 3 e 4); passaram a 2026-11-28 (Windows Sandbox, quatro cenários) e são
  nativos por omissão desde a 0.3.0. A definição `rscoop_use_scoop` do Scoop (lista ou texto com vírgulas) nomeia os
  comandos a entregar ao Scoop (`cmd::USE_SCOOP`, `scoop_commands`); `RSCOOP_NATIVE=0` entrega todos os que instalam ou
  removem (`held_back` em `cmd/mod.rs`; nos testes, `rscoop_native(…, false)`).
- Cache SQLite do Scoop (`use_sqlite_cache`, 2026-11-28): `rt_scoop::db` faz as linhas do `scoop.db` como o
  `Set-ScoopDB` (comparadas com a base que o Scoop fez) e lê-as como o `Find-ScoopDBItem`; `cmd/scoopdb.rs` atualiza-a
  no `update` (pelo `git diff --name-status`), no `bucket add` e no `bucket rm`; o `search` e o `app@versão` leem-na.
  Ligar a definição continua no Scoop. Cenário `sqlite` do Sandbox.
- Saída: tabelas e pares só por `Ctx::table` e `Ctx::pairs`, mensagens de passo e de sucesso por `Ctx::say_as`; as cores
  (`cmd/paint.rs`, por coluna) só com `rscoop_color_output` num terminal, nunca com `--json` nem `NO_COLOR`; nos testes,
  `FORCE_COLOR` por `rscoop_with`.
- Extração (2026-11-29): `cmd/extract.rs` faz o `Invoke-Extraction` do que é do 7-Zip (o mesmo `7z.exe`, argumentos,
  registo, `.tar` interior e `robocopy` do `extract_dir`); o resto, e as mensagens de erro, no código do Scoop. Os
  scripts e o `Invoke-Installer` só correm quando a manifesta os tem (`install::has_script`, `has_installer`,
  `needs_session`): uma aplicação sem eles não arranca PowerShell (`docs/rscoop.pt.md` §24).
- Hook (2026-11-29): as funções `scoop` e `sco` do `rscoop-cli hook` põem `RSCOOP_HOOK=1`; o que iria para o Scoop sai
  com 98 (`delegate::IN_SESSION`) e a função corre o Scoop na sessão; com o hook, `install`/`update`/`uninstall`/
  `import` com scripts vão inteiros para o Scoop; `delegate::nested` dentro do `import` (`docs/rscoop.pt.md` §27).
- Falhas (2026-12-02): `install`/`update`/`uninstall` de várias aplicações continuam depois de uma que falha e dizem no fim quais (`machinery::stop_on_error`, `failed_at_end`; `rscoop_stop_on_error` repõe o Scoop). `schedule` (`cmd/schedule.rs`): tarefa do utilizador no Agendador (`schtasks /xml`, `conhost --headless`), passos `update`, `cleanup`, `backup`, `checkup` (`docs/rscoop.pt.md` §28). `repair` (`cmd/repair.rs`): o que o `status` mostra corrigido com os comandos do `sco` (`reset`, `uninstall` + `install` até 3 vezes, `update`; pergunta antes de remover, `-y`/`-k`; §29).
- `update -r`/`--restart` (2026-12-05, só do rscoop-cli: o `--force` do Scoop é outra coisa): `cmd/restart.rs` fecha o que corre da aplicação depois de descarregar e lança de novo, a partir do `current`, os programas com janela de topo (`rt_sys::procs`, partilhado com o rpause: linha de comandos, pasta, pai, fechar, lançar; `System::launch_of`/`close`/`start`); o `schedule` é diário por omissão com `update * --restart` (`--no-restart`). `docs/rscoop.pt.md` §33.
- Ajuda (2026-12-02): `sco`, `sco -h` e `sco help` (também pelo hook, desde 2026-12-05) são a lista do `scoop help` com quem corre cada comando, os comandos só do rscoop-cli e as definições (`cmd/help.rs`, §30); a verificação está no `checkup full`.
- `bucket add-fast` (2026-11-29, só do rscoop-cli): `git clone --depth 1`; o `app@versão` faz `git fetch --unshallow`
  quando precisa do histórico (`bucket::is_shallow`, `deepen`; `docs/rscoop.pt.md` §25).
- Fase 4 (em curso): `cmd/install.rs` (`install_app`, também usado pelo `update`), `cmd/update_apps.rs` e
  `cmd/import.rs`. A extração (`Invoke-Extraction`) e os scripts correm no código do Scoop; o `download.rs` dá o
  `to_cache` ao `download` e ao `install`.
- Fase 3: `cmd/shim.rs` (`shim add|rm|list|info`), `cmd/reset.rs`, `cmd/uninstall.rs` e `cmd/machinery.rs` (o que
  partilham: shims de uma aplicação, mensagens do ambiente, processos a correr) sobre os módulos `shims`, `links`,
  `env`, `shortcuts`, `system` e `hooks` do `rt-scoop`. O `Ctx` leva um `rt_scoop::system::System`: o `WinSystem` no
  programa, um `FakeSystem` nos testes (`cmd/tests_ops.rs`, com uma biblioteca do Scoop falsa para os scripts).
  Os scripts dos manifestos correm no código do próprio Scoop (`rt_scoop::hooks::Host`), nunca recriados aqui.
  Um só PowerShell por comando: `machinery::Scripts` toma a sessão guardada da aplicação anterior (`take_kept`),
  `warm` arranca-a enquanto os ficheiros vêm e o `end_kept` do `cmd::run` fecha-as (`docs/rscoop.pt.md` §20).
- A leitura da instalação e as escritas comuns (configuração, remoção) estão no crate `rt-scoop`; não duplicar regras
  do Scoop aqui.
- Casos que reporiam ou substituiriam alguma coisa (repositório do Scoop, bucket `main`) vão para o Scoop.
- Remover só com `rt_scoop::disk::remove_tree`, que nunca segue ligações. Nomes de bucket e de alias são validados
  antes de qualquer caminho se formar.
- `sandbox/sandbox.ps1` faz a comparação diferencial no Windows Sandbox (o Scoop e o rscoop-cli nos mesmos passos,
  cada um numa Sandbox nova; descarrega da Internet dentro delas). Ver `docs/rscoop.pt.md` §12.
- `.github/workflows/scoop-compat.yml`: os mesmos cenários em runners do GitHub (`sandbox.ps1 -OnRunner`, que recusa correr fora do GitHub Actions); uma diferença falha a execução (`docs/rscoop.pt.md` §32).
- `compare.ps1 -Exe … [-Root …]` compara com o Scoop oficial (só leituras). Correr depois de mexer em `cmd/` ou no
  `rt-scoop`.
- Os testes que escrevem (`cmd/tests_write.rs`) usam instalações fictícias, repositórios git no disco, um servidor
  HTTP local e um `scoop.ps1` que só regista o que lhe pedem. Nunca ensaiar escritas nas instalações verdadeiras sem
  pedir.
- Os campos de `--json` e os textos de `Info` do `export` são os do Scoop, em inglês (o `import` lê-os).
- O manifesto `bucket/rscoop-cli.json` tem `"bin": ["rscoop-cli.exe", ["rscoop-cli.exe", "sco"]]` desde a 0.2.0 (lançada a 2026-11-27).

## Módulos da verificação

- `paths.rs` — `clean`/`normpath`/`norm`, `extract_paths` (regra das aspas: só contam se estiverem mesmo à volta do
  caminho, incluindo o `\"` dos `.reg`), `scoop_root_of`, leitura de texto (BOM, UTF-16 sem BOM, Windows-1252).
- `sys.rs` — tipo de ligação pela etiqueta de reparse (`FindFirstFileW`), junções por `FSCTL_SET_REPARSE_POINT`,
  `same_file`, `%VAR%`, hora local, língua do Windows, `WM_SETTINGCHANGE`.
- `lnk.rs` — leitor de `.lnk` (MS-SHLLINK) com destino, pasta, argumentos e ícone (o de `rt_sys::lnk` só dá o
  destino); `build` para os testes.
- `registry.rs` — trait `Registry` (`WinRegistry`, `FakeRegistry` só nos testes).
- `checks.rs` — `Context` (raízes, cache, `scoop.db`, memória de `exists`) e as dez verificações; `configs` corre em
  várias threads (`parallel`).
- `fix.rs` — `Fixer`; os atalhos são recriados por um script PowerShell (WScript.Shell), injetável nos testes.
- `cache.rs` — cache SQLite própria (`files_v1`: chave `tipo|caminho normalizado`, tamanho, mtime em ns, dados) e
  leitura do `scoop.db` do Scoop.
- `index.rs` — índice do `search` e do `list` (`%LOCALAPPDATA%\rscoop\index.db`, `files_v1`: caminho, tamanho,
  mtime, dados em texto), carregado só para as pastas do comando; `RSCOOP_INDEX=0` desliga-o, e nos testes só existe
  com `LOCALAPPDATA` dado por `rscoop_with`. O resultado tem de ser igual ao de sem índice (teste
  `search_and_list_the_same_with_the_index`).
- `report.rs`, `cli.rs`, `text.rs` + `strings.txt` (chave, en, pt, es: o `text.rs` é só `rt_cli::Texts` com a
  tabela; língua por `rt_cli::language("RSCOOP_LANG")`; não usa o `rt_core::i18n`, que é para as aplicações com
  interface em 10 línguas).

## Regras

- Perfil `release-small`. Dependências: `rt-scoop`, `rt-sys` (`net`), `rt-core` (JSON), `rt-cli`, `regex-lite`,
  `rusqlite` com `bundled`, `windows-sys`.
- Os testes criam as árvores em `target\rscoop-tests` (nunca no TEMP, por causa do Bitdefender).
- Em Linux compila (o CI corre clippy no workspace todo) mas só diz que precisa do Windows.
