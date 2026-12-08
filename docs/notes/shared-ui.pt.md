# Impressão, diálogos desenhados e Reciclagem (crates partilhados)

- Impressão (2026-11-24, só Windows; rview e rpad): `rt_sys::win::print` (o diálogo `PrintDlgW`, `Printer` com
  `page_size`/`render_dpi` até 300 ppp e `print` que manda páginas em bitmap por `StretchDIBits`; `named` abre uma
  impressora sem diálogo, para testes) e `rt_ui::print` (`TextJob`, `plan`/`geometry`/`draw_page` para texto
  colorido, `frame`/`draw_frame` para o cabeçalho e o rodapé, `start`/`start_text` que mostram o diálogo e imprimem
  numa thread, `highlighted_lines` pelo `rt-syntax`). As outras aplicações não imprimem. Em Linux ainda não há.
- Diálogos de ficheiros desenhados (2026-12-08, pedido do utilizador: os do Windows não seguem o tema da janela):
  `rt_ui::files::FileDialog` (Abrir um ou vários, Guardar com "substituir?", Pasta; sítios do `rt_sys::places`,
  colunas que ordenam, caminho editável, filtros, teclado). As páginas pedem-nos pelo `Dialogs` de sempre: o
  `rt_ui::page::DrawnDialogs` anota o pedido, a janela mostra-o (`Questions::files`, `window_event`, `draw`) e corre
  outra vez o comando com a resposta; uma cadeia (pasta → confirmação) guarda as respostas até o comando não pedir
  nada novo. Usado no rdup, rsize, rclean, rinst, rcare, rpack, rview (Abrir) e rwall; e no rpad desde 2026-12-08 (ver o
  `apps/rpad/CLAUDE.md`, `asking.rs`). Fica com os do sistema o rlaunch (janela do menu pequena demais).
- Tipo de letra e Imprimir desenhados (2026-12-08, mesmo pedido): `rt_ui::font::FontDialog` (famílias de
  `rt_sys::fonts`, procura, só largura fixa, tamanho, amostra no `FontId::Sample` do `rt-gfx`, `Gfx::set_sample`; rpad)
  e `rt_ui::printing::PrintDialog` (impressoras de `rt_sys::win::print::printers`, cópias, páginas; as que imprimem
  para ficheiro pedem o nome com o `FileDialog` Guardar), que `rt_ui::print::start_on` imprime (`named` + páginas e
  cópias; rview e rpad). O `PrintDlgW` saiu. O `Message::choice` dá perguntas com três botões (Guardar/Não guardar/Cancelar).
  As mensagens têm ícone como as do Windows (`rt_gfx::dialog::Icon`, `Message::with_icon`, pedido do utilizador): `?` nas
  perguntas, aviso nas escolhas, nas confirmações das páginas e no "substituir?", erro nos erros do rpad; a largura segue o
  texto (360 a 600 px; `rt-ui` `message::screenshots` ignorado grava `target/screens/message-*.png`).
- Reciclagem rápida (2026-12-08): `rt_sys::recycle_each` (progresso e Parar) muda o nome para o `$Recycle.Bin` num
  disco fixo (`rt_sys::win::bin`, `$I` v2 como o Explorador) e deixa o resto ao `SHFileOperationW`; `recycle_many` usa-o.
