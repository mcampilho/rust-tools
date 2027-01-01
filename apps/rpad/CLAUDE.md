# rpad — editor de texto/código portátil em Rust

Editor para Windows e Linux num único executável (~5 MB em Windows): separadores, codificações e
fins de linha, procura/substituição (regex), multi-cursor, realce de sintaxe,
dobragem, ferramentas de texto, XML, pré-visualização de Markdown, recuperação
após crash, modo residente (`--tray`). Sem telemetria; rede só em "Procurar atualizações…". Funcionalidades,
atalhos e limitações estão no `README.md`.

## Comandos

```powershell
./dev.ps1 build --profile release-small -p rpad
./dev.ps1 test -p rpad        # 159 testes (157 em Linux); os do código partilhado estão nos crates
./dev.ps1 clippy -p rpad --all-targets
```

Correm na raiz do repositório. Saída: `target\release-small\rpad.exe`. Rust 1.88+, alvo `x86_64-pc-windows-msvc`.
`build.rs` (com `rt-build`) embebe ícone, versão e manifesto (Common Controls 6, DPI per-monitor v2, long paths).

## Arquitetura (`src/`)

- `doc` — buffer rope (`ropey`), multi-seleção, undo/redo transacional, operações de edição.
- `io` — deteção/descodificação/codificação estrita de encodings; leitura e gravação atómica.
  Gravar um ficheiro que já tem caminho (Ctrl+S, Gravar tudo, gravar ao perder o foco) é feito por uma thread
  (`app/saver.rs`, 2026-12-04): medido, `FlushFileBuffers` num HDD custa ~30 ms e o `ReplaceFileW` com a cópia do
  histórico numa partilha de rede 40–300 ms, na thread da janela. O documento fica "modificado" até o resultado voltar
  (`App::poll_saves`, acordado pelo `waker`) e só fica limpo se o texto não mudou entretanto (`Buffer::version`).
  Fechar separador, sair, recarregar e gravar "no sítio" (`save_doc`: Gravar como, ficheiro novo, só-leitura) esperam
  por `wait_saves`. Sem `waker` (testes) grava-se logo. `measure_save` (em `io/file.rs`) mede cada passo numa pasta.
- `syntax` — folding e outline; as linguagens e o lexer incremental por linha vêm de `rt-syntax`.
- `search` — planeamento de find/replace e find in files.
- `tools` — transformações de texto, verificador/formatador XML.
- `app` — estado, comandos, sessão, recuperação, definições, input. Fala com o SO através
  do trait `Host` (diálogos, clipboard), o que permite testes de fluxo completos sem janela.
- `ui` — widgets, vista do editor, preview Markdown; o desenho no CPU vem de `rt-gfx`.
- `main.rs` — a janela e o ciclo de eventos; o `impl Shell` está repartido por `input.rs` (teclado, rato, cursor), `menus.rs` (menus e o seu tema) e `render.rs` (desenho e árvore para leitores de ecrã). A criação da janela, o ícone e as teclas de acesso vêm do `rt-ui`.
- `win` — Win32 de `rt-sys` (menus com dark mode via `WM_UAHDRAWMENU`, diálogos, tray, instância única),
  com a identidade do rpad e os seus tipos de ficheiro; `win/assoc.rs`: os tipos para "Editar com o rpad" e
  editor predefinido (`rt_sys::win::assoc`, só HKCU), pelo menu Ficheiro › Integração com o Windows ou
  `--register`/`--associate`/`--unregister` (tratados no `main.rs`, não na `App`). "Definir como editor
  predefinido" abre o painel `rt_ui::assoc::AssocPanel` (`Shell::assoc`; 2026-11-14): tipos a marcar, quem abre
  cada um, "Abrir com…", Aplicar. `.inf` e `.url` acrescentados nesse dia; o `--associate` deixa o `.url` de fora
  (`NOT_BY_DEFAULT`: o duplo clique num atalho de Internet abre o navegador). `.bat` e `.cmd` (2026-11-24): o rpad
  tornava-se o programa predefinido deles (`HKCU\…\Classes\.bat` = `rpad.code`, por cima do `batfile` do Windows) e o duplo
  clique abria o editor em vez de executar; agora `rt_sys::win::assoc::RUNNABLE` (`.bat .cmd .com .exe .msi .scr .lnk
  .pif`) nunca é predefinido, mesmo que se peça, e onde já era é devolvido ao Windows ao Aplicar ou no `--associate`
  (o painel mostra-os "(it runs when opened)" e não os deixa marcar). Ficam com "Editar com o rpad". "Iniciar com o Windows"
  (`Command::Autostart`, `rt_sys::autostart`) também é tratado no `main.rs`; fica nesse submenu (no Linux em
  Ferramentas › Preferências) porque todas as letras dele já são teclas de acesso no menu Ficheiro.
- `trace.rs` (2026-11-17, provisório): `handoff.log` na pasta das definições regista cada arranque com ficheiros (para
  que rpad vão, visível/minimizado, se foram entregues) e o que a janela aberta recebeu e abriu. O utilizador viu
  ficheiros do menu de contexto não abrirem ("nada, nem separador") com o rpad aberto e minimizado; a causa ainda
  não foi encontrada no código. Tirar quando estiver resolvido. Em 2026-11-24 o `handoff.log` (56 linhas) mostrava todas as
  entregas recebidas e abertas (nenhum "NOT opened"), por isso a falha é visual: a janela escondida (tabuleiro) ou
  minimizada abria-se atrás das outras. Corrigido o que se vê no código: `rt_sys::win::hand_off` (com `activate`) espera até
  1 s que a janela fique visível e é o processo acabado de arrancar pelo clique do utilizador que a traz para a frente
  (restaura e `SetForegroundWindow`); `Shell::open_files` também restaura a janela minimizada. **Não verificado a sério**
  (o utilizador tem o rpad aberto e as instâncias reconhecem-se todas pela mesma janela): o `trace.rs` fica até ele confirmar.
- Substituir o Bloco de Notas (2026-11-24, pedido do utilizador, só Windows), duas maneiras em Ficheiro › Integração
  com o Windows. **Leve** (`Command::ReplaceNotepad`, a recomendada): `rt_sys::win::notepad::user_replace` põe o valor
  predefinido de `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\notepad.exe` = caminho do rpad.exe (sem
  administrador, sem flag: a linha chega como foi escrita; `--unregister` também a tira); o ShellExecute (Win+R, Iniciar,
  muitos programas) respeita-o, testado nesta máquina também com um caminho com espaços; `CreateProcess` direto e a linha
  de comandos não. Foi acrescentada porque o Bitdefender (Advanced Threat Defense) classificou como malware o rpad.exe
  elevado a escrever o IFEO — nem a chave ficou escrita e o `rpad.exe` instalado foi para a quarentena. **Da máquina**
  (`Command::ReplaceNotepadAll`), no estilo do Notepad3: `rt_sys::win::notepad` põe o valor `Debugger` =
  `"<rpad.exe>" --from-notepad` em `HKLM\…\Image File Execution Options\notepad.exe` (vistas de 64 e 32 bits; `state`
  lê-se sem direitos; `restore` só tira o valor se for o nosso e apaga a chave se ficar vazia; testado em chaves de
  `HKCU\Software\rust-tools-test`, nunca no HKLM). Como HKLM pede administrador, `Shell::replace_notepad` pergunta
  (`Host::confirm`) e numa thread corre `change_notepad`: elevado → direto; senão `rt_sys::win::run_elevated_wait`
  (`--replace-notepad`/`--restore-notepad`, tratados cedo no `main`, que saem com 0 ou 1) e `UserEvent::Notepad`
  volta com o resultado ("cancelled" = o utilizador disse não ao UAC, sem mensagem). O Windows lança
  `rpad --from-notepad <linha de comandos do Bloco de Notas>`: `notepad::normalize` (primeira coisa no `main`) tira
  a flag, o caminho do notepad.exe e as opções `/x`, junta o resto como um só ficheiro se existir (o Bloco de Notas
  toma a linha toda) e dá `.txt` a um nome sem extensão. Não verificado de verdade no HKLM nem com o UAC (a máquina
  de desenvolvimento não deu administrador a esta sessão): só o registo em chaves de teste e o arranque simulado
  (`rpad --new-window --from-notepad C:\Windows\System32\notepad.exe /p "…\my notes.txt"` abre só esse ficheiro).
  Se o rpad.exe se mexe ou apaga, o Bloco de Notas deixa de arrancar até restaurar (README).
- Imprimir (2026-11-24, pedido do utilizador, só Windows): `Command::Print` (Ficheiro › Imprimir, Ctrl+P) é tratado
  no `main.rs` (`Shell::print_active`): monta um `rt_ui::print::TextJob` (linhas coloridas por `highlighted_lines` com as
  cores do tema claro, números de linha e largura de tabulação das definições, quebra de linhas, 10 pt) e chama
  o diálogo desenhado `rt_ui::printing::PrintDialog` (`Shell::printing`, `print_event`; desde 2026-12-08) e depois
  `rt_ui::print::start_on`, que imprime numa thread; o fim volta por `UserEvent::Printed`. O papel é sempre branco e as cores as do tema claro, qualquer que seja o tema da janela.
- Melhorias vindas da comparação com o Notepad++, o Notepad3 e o notepad4 (2027-01-01, pedido do utilizador; sem plugins):
  - **Indentação por documento**: `doc/indent.rs` (`.editorconfig` → texto → makefile/Go) em `Doc::indent`; ler sempre
    `App::indent_cfg()`/`tab_width()`, nunca `settings.tab_width`. `indent_chosen` = escolhida pelo utilizador.
  - **Marcadores**: `Buffer::marks`, movidos em `Buffer::splice` (o único sítio que altera o texto em edições e undo). Os que se
    perdem com uma linha apagada ficam na transação (`lost`), e voltam ao anular. Uma operação que reescreve um
    bloco inteiro perde-os; por isso `move_lines` faz saltar a linha vizinha em vez de reescrever o bloco.
  - **Fechos automáticos**: `App::type_pair` (`input.rs`); só se salta ou apaga um fecho que o rpad escreveu (`Buffer::closers`).
  - **Acompanhar ficheiro**: `app/follow.rs`, uma thread por documento que acorda a janela; o texto entra por
    `append_external`/`set_external`, que não criam passo de undo, e por isso o documento fica só de leitura.
  - **Recarga automática**: `App::auto_reload`, de 2 em 2 s (`DISK_CHECK`) na thread da janela, só com a opção ligada.
  - Realce de ocorrências (`App::word_to_mark`) procurado só nas linhas visíveis, parado enquanto se escreve.
- Segundo grupo da mesma comparação (2027-01-01, pedido do utilizador):
  - **Linhas alteradas**: `doc/diff.rs` compara o texto com `Buffer::saved` e `Buffer::opened` (cópias baratas do `Rope`), em
    `Doc::ensure_changes`, chamado ao desenhar; acima de 1 MB só quando se para de escrever. Comparar em vez de
    seguir edições faz com que anular limpe as marcas.
  - **Só as linhas que coincidem**: `Doc::only` (linhas mostradas), respeitado por `is_hidden`/`next_visible`/`prev_visible`;
    é calculado em `App::update_matches`. Para a barra de deslocamento usar `shown_count`/`shown_before`/`nth_shown`.
  - **Separadores**: os fixados (`Doc::pinned`) estão sempre no início de `docs`; `App::drag_tab` usa `tab_spans`.
  - **Completar palavras**: `app/complete.rs`; a lista só vale enquanto o texto e o cursor forem os mesmos (`suggestions`).
  - **Substituir em ficheiros**: `app/replace_files.rs` (uma thread) e `search::files::replace_in`, que recusa fins de
    linha misturados e tudo o que não volte a dar os mesmos bytes; há sempre cópia no histórico local, mesmo com ele desligado.
- Terceiro grupo da mesma comparação (2027-01-01, pedido do utilizador):
  - **Duas vistas** (`app/split.rs`): a `App` trabalha sempre na vista em uso (`active`, `layout`, estado do `Doc`); a outra
    fica em `Split::other`, com os seus lugares no texto em `Buffer::pins` (movidos por `splice`). Desenhá-la ou
    deslocá-la é `App::in_other_pane`, que troca as duas, corre e volta a trocar; lá dentro `other_pane` é verdadeiro. Usar
    `show_sels` e não `set_sels` nessa troca, senão a escrita deixa de se juntar num só passo de undo.
  - **Atalhos** (`app/keys.rs`): `shortcut`/`lookup` leem a tabela de `keys::bindings()` (os `BINDINGS` mais o `shortcuts.txt`),
    nunca os `BINDINGS`. A tabela é `thread_local`. Os nomes dos ficheiros do utilizador vêm de `Command::id()`: um comando com
    parâmetro precisa de um nome aí, e mudar o nome de uma variante do enum parte os ficheiros dos utilizadores.
  - **Macros** (`app/macros.rs`): `key`, `text_input` e `dispatch` são os invólucros que gravam; o trabalho está em `key_run`,
    `text_run` e `dispatch_run`, e é por aí que se reproduz, com um `Host` que não pergunta nada. Um comando novo que não
    deva ser gravado entra em `recorded`. O `drawn_run` corre a mesma ação outra vez depois de uma pergunta, por isso repõe a
    gravação (`mark`/`rewind`). O que termina uma macro chama `halt_macro`.
  - **JSON** (`tools/json.rs`): trabalha sobre os tokens, sem ler os valores, para não mudar números nem perder comentários.
  - Linguagens novas: ver `rt-syntax` (`lex_php`: HTML com código entre `<?php` e `?>`; `opens_block` para o Enter indentar).
- `links.rs` (2026-11-24, pedido do utilizador): ligações `http(s)://`, `mailto:` e `www.` por linha; o `ui/view.rs`
  sublinha-as e o duplo clique (`App::mouse_down`) abre-as com `rt_sys::open_url` (o Ctrl+clique é multi-cursor).
- Diálogos desenhados (2026-12-08, pedido do utilizador: os do Windows não seguem o tema): `asking.rs`. O `WinHost`
  tem o trait `Sys` (os diálogos do sistema, `zenity`/`kdialog` em Linux) e o `Host` passa por `Drawn`: o que o
  utilizador começa (`Shell::command`, `action`, `key_input`, a pergunta de `quit`) corre em `drawn_run`; uma pergunta
  sem resposta fica anotada e recebe a resposta que não muda nada (Cancelar, Não, nenhum ficheiro), e no fim é mostrada
  (`Asking`: `Message` com 2 ou 3 botões, `FileDialog`, `FontDialog`); a resposta fica guardada e o mesmo corre outra
  vez (`Again`), até não haver pergunta nova. Uma tecla ou um clique repete-se como o comando que correu
  (`App::replay`: o primeiro `dispatch`, ou o texto da paleta `Prompt`), porque a paleta já fechou. Com a janela
  escondida (sair pelo tabuleiro) usam-se os do sistema. Experimentado no ecrã (cópia `rpaddev.exe` com
  `rpad.portable`): Ctrl+W → Guardar → Guardar como → gravado e fechado; Abrir; tipo de letra; Imprimir para PDF.
- `Host::info` não abre caixa do sistema: a mensagem (About, `--help` sem consola...) é desenhada na janela,
  com o tema (`Shell::dialog`, `rt_gfx::dialog::draw_message`). `--tray` com a janela maximizada da última
  vez: maximiza só ao mostrar (`maximize_on_show`), porque maximizar mostra a janela no Windows.
- `linux` — de `rt-sys`: Clipboard (arboard), diálogos (zenity ou kdialog), tema, tipos de letra
  (fontconfig), instância única por socket Unix com passagem de ficheiros, tray por StatusNotifierItem.
- `ui/menu.rs` — menus desenhados na janela, só fora do Windows: estado e navegação em `rt-gfx`; `view.rs`
  desenha-os. Vêm da mesma `menu_tree` dos menus nativos. Em Linux, `cfg(not(windows))` significa Linux.
- `i18n/strings.txt` — traduções: uma linha por string, chave = texto en-US, colunas separadas
  por tabs. Labels de menu levam o seu próprio `&`; ja/zh usam `ファイル(&F)`.

## Regras

- `unsafe` só para chamadas Win32 (em `rt-sys` e poucas exceções), sempre com comentário `SAFETY`.
- Nunca corromper texto em silêncio: encodings não representáveis são recusados, não substituídos.
- Qualquer string visível nova precisa de linha completa em `strings.txt` (os testes verificam
  placeholders `{}`, quebras de linha e exatamente uma tecla de acesso nos menus).
- Dentro de cada menu, as teclas de acesso não se repetem em nenhuma língua (`rt_core::menu::access_key_clashes`,
  com teste). Os menus de contexto do editor e dos separadores estão em `app/commands.rs` para o teste os ver.
- Nada de rede; o preview de Markdown nunca abre links nem busca imagens.
- Em Linux, esconder a janela destrói-a e mostrar cria-a de novo, porque o Wayland não esconde janelas.
- Em Linux, gravar segue ligações simbólicas e respeita a falta de permissão de escrita no ficheiro,
  porque o `rename` só precisa de direitos na pasta.
- `README.md` e `README.pt.md` são atualizados em conjunto.

## Git

Faz parte do monorepo `rust-tools`: ver o `CLAUDE.md` da raiz.
