# rkeys — macros de teclas por programa, portátil, em Rust

Uma tecla especial escreve uma sequência de texto e teclas no programa da frente; cada programa tem as suas macros.
Só Windows (`platforms = "windows"`); um único executável (1,9 MB, `release-small`). Pedido do utilizador
(2026-12-10): exemplo F10 no rpad → `CTRL+H amanha TAB amanhã ENTER`; teclas F1–F12, PrtScn, ScrLk, Pause, Insert,
Home, PgUp, Delete, End, PgDn, Backspace, Tab, CapsLock, Enter, Shift e Ctrl esquerdo e direito, Win, Alt esquerdo,
Alt Gr, Num Lock, Esc; programa escolhido entre os que correm; macros guardadas. Funcionalidades no `README.md`.

Decidido nesse dia:
- Nome rkeys; sequências em texto livre (sem gravação); programa pelo caminho, com o nome como reserva (programa
  mudado de sítio: `Report::Moved` atualiza o caminho).
- Teclas normais engolidas; modificadores disparam ao largar, tocados sozinhos (≤ 1 s, sem outra tecla nem clique),
  e não são engolidos. Depois do Alt, Alt Gr e Win vai a tecla de máscara 0xE8 (não abre o menu nem o Iniciar).
- Regra de janela por macro: maximizada ou não / só maximizada / só não maximizada; minimizada nunca.
- Programas elevados bloqueados; Ficheiro › Reiniciar como administrador (`--admin`, `--data-dir` com a pasta do
  utilizador, como o rpause).
- O Fn não chega ao Windows: não é possível (dito ao utilizador).

## Comandos

```powershell
./dev.ps1 build --profile release-small -p rkeys
./dev.ps1 test -p rkeys -p rt-sys
./dev.ps1 clippy -p rkeys -p rt-sys --all-targets
./dev.ps1 test -p rkeys --lib screenshots '--' --ignored   # apps/rkeys/target/screens/*.png
```

## Arquitetura (`src/`)

- O hook e o envio estão no `rt_sys::win::keys`: `hook` (`WH_KEYBOARD_LL` e `WH_MOUSE_LL` num fio próprio; o
  handler devolve `true` para engolir), `send` (`SendInput`: unidades Unicode com `KEYEVENTF_UNICODE`, teclas com scan code e
  flag extended; marca `dwExtraInfo` = `0x524B4559`, "RKEY", para o hook reconhecer as suas), `front` (janela raiz da
  frente, pid, fio, minimizada, maximizada), `path_of`, `key_for_char` (`VkKeyScanExW` no layout do fio da frente),
  `is_down`.
- `keys.rs` — `TRIGGERS` (34 teclas: id, rótulo, vks; "win" é 0x5B e 0x5C), `of_vk`, `of_id`, `rows()` para o
  seletor, `is_modifier`.
- `sequence.rs` — `parse` → `Step` (`Text`, `Press{mods,key}`, `Wait`, `List{name,random}`); nomes só em maiúsculas sozinhos, em
  qualquer caixa nas combinações; aspas para texto exato; `plan` → `Action` (`Send`, `Sleep`); `MAX_WAIT`. O texto vai pelas teclas do layout (com Shift; Caps Lock
  ligado troca as letras, `caps_lock`) e só o resto (Alt Gr, teclas mortas — `key_for_char` recusa-as —, outros
  alfabetos) por `KEYEVENTF_UNICODE` (2026-12-11): o winit entrega o `VK_PACKET` como tecla `Unidentified`, que o
  rpad deitava fora (corrigido no `apps/rpad/src/input.rs`), e muitos jogos ignoram-no.
- `lists.rs` — as listas de `<nome>` (por ordem) e `<?nome>` (ao acaso, nunca a mesma duas vezes seguidas),
  pedidas pelo utilizador em 2026-12-11: `lists\<nome>.txt`, uma linha por item, para todos os programas; lidas a
  cada disparo (`decode`: UTF-8/UTF-16 com BOM, senão UTF-8, senão Windows-1252); `Lists::fill` troca as listas por
  texto no fio emissor e guarda a última linha de cada uma em `lists.txt`; lista em falta ou vazia → nada escrito,
  `Typed::NoList`. Ficheiro › Abrir a pasta das listas.
- `macros.rs` — `Rule`, `Macro`, `Program`, `Table` (`find(path, exists)`: pelo caminho, senão pelo nome se o
  caminho já não existe); `macros.txt` em blocos `[program]` com `path=`, `name=`, `key=<id> <regra> <sequência>`,
  escrito em `.tmp` + rename.
- `watch.rs` — máquina de estados do disparo, sem Windows (testada com um `Board`): toque de modificador, teclas
  guardadas e repetição (1,5 s), o Ctrl falso do Alt Gr (scan 0x21D, `altgr_ctrl`), máscara `MASK`.
- `engine.rs` — `Engine`: o hook chama `Watch` com uma cache (janela, pid, caminho); um fio emissor escreve uma macro
  de cada vez (`AtomicUsize` de pendentes) e pára se a janela da frente mudar; `Report::Fired`/`Moved` para a janela.
- `picker.rs` — candidatos do seletor de programas: processos com janela, sem os anfitriões do sistema (`HOSTS`),
  nome pela descrição do executável, `locked` para os elevados.
- `page.rs` — `KeysPage` (lista de programas, macros, caixa de texto `rt_core::textedit`, seletor de tecla e de
  regra, gravação adiada 700 ms, acessibilidade); `syntax_text`, `shortcuts_text`.
- `shell.rs` — janela winit, menus, ícone na área de notificação (Abrir, Pausar/Retomar, Sair), `--tray`,
  `--admin`, `--data-dir`, instância única (copydata).
- `commands.rs`, `settings.rs` (tema, língua, janela, `delay` 20 ms, `paused`), `storage.rs`, `ui/`,
  `i18n/strings.txt` (10 línguas; testes: chamadas `tr`/`tf`, menus, teclas de acesso, desenho).

## Regras

- Nunca escrever numa janela minimizada nem noutra que não a que disparou a macro.
- As teclas enviadas pelo rkeys nunca disparam macros (marca `dwExtraInfo`).
- Experimentar o hook só com o executável dentro do projeto (Bitdefender), nunca do `%TEMP%`.
- Qualquer string visível nova precisa de linha completa em `strings.txt`.
- `README.md` e `README.pt.md` são atualizados em conjunto.

## Git

Faz parte do monorepo `rust-tools`: ver o `CLAUDE.md` da raiz.
