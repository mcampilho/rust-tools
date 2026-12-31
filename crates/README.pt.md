# Crates partilhados

[English version](README.md)

O código que o rcalc, o rpad, o rview, o rsize, o rdup, o rwall, o rpack, o rinst, o rclean e o rpause têm em comum. Uma nova ferramenta do mesmo
tipo (um único executável que desenha a sua própria interface no CPU) parte destes
crates e só escreve o que é seu.

| Crate | O que dá | Depende de |
| --- | --- | --- |
| `rt-cli` | O que as aplicações de linha de comandos (`*-cli`) partilham: os textos de uma aplicação em inglês, português e espanhol, com a língua escolhida por uma variável de ambiente ou pelo sistema (`Texts`, `language`), uma verificação da tabela (`table_problems`) e os tamanhos como o `du -h` os escreve (`human`) | rt-sys |
| `rt-core` | Dez línguas de interface (`i18n`), definições num ficheiro `chave=valor` com modo portátil (`store`), a árvore de menus (`menu`), um leitor de JSON pequeno (`json`), uma linha de texto em edição: cursor, seleção, palavras, colar (`textedit`), nomes por ordem com os números pelo valor (`natural`) | nada |
| `rt-lizard` | Compressão LZ5 e Lizard para o rpack: as tramas, sobre os compressores de blocos originais em C (`c/`, BSD de 2 cláusulas) | twox-hash, cc |
| `rt-dups` | Procura de ficheiros e pastas duplicados: a pesquisa (`search`: leitura com o `rt-scan`, depois o tamanho, os primeiros e últimos bytes e o BLAKE3 do conteúdo inteiro), a cache de hashes (`cache`), pastas que são cópias umas das outras (`folders`), os filtros e a leitura do texto das suas caixas (`filter`), e pastas para testes (`testing`) | rt-core, rt-scan, blake3, windows-sys |
| `rt-clean` | O que o limpador limpa, sem janela: os alvos (temporários, caches, atalhos, entradas do registo), medi-los e removê-los (`targets`, `clean`, `managers`, `registry`, `shortcuts`), e o que o serviço com privilégios guarda disso (`snapshot`) | rt-core, rt-sys, rt-svc |
| `rt-inst` | Os programas instalados (`inventory`: o registo, `msi`, `appx`, dpkg e rpm em `linux_pkgs`), e o inventário como fotografia do serviço com privilégios (`snapshot`) | rt-sys, rt-scan, rt-svc |
| `rt-svc` | O serviço com privilégios (ver [docs/service.pt.md](../docs/service.pt.md)): o protocolo (`codec`, `frame`, `proto`), o pipe, os níveis de um cliente pelo token, a verificação da pasta de onde o serviço corre, e o cliente que as ferramentas usam (`client`). Noutros sistemas o cliente não acha serviço | windows-sys |
| `rt-gfx` | Desenho com tiny-skia e texto com ab_glyph (`gfx`), disposição de texto monoespaçado (`layout`), menus desenhados na janela (`menu`), painel de mensagens e texto cortado com reticências (`dialog`) | rt-core, tiny-skia, ab_glyph |
| `rt-sys` | Clipboard, tema, língua, links, hora local, Reciclagem ou lixo, atalhos do Windows lidos sem COM (`lnk`), chaves e valores do registo guardados num `.reg` e depois apagados (`regfile`), as pastas do utilizador e os discos (`places`), os tipos de letra instalados e os seus ficheiros (`fonts`); em Windows: as impressoras e a impressão (`print`), mensagens da janela principal, instância única, direitos de administrador, menus nativos e escuros, diálogos, ícone de notificação com um menu da própria aplicação (`tray::popup`), a consola de onde um programa foi arrancado (`print_to_console`), integração com o Explorador para o utilizador atual (`assoc`: tipos de ficheiro e pastas), o nome dos tipos de ficheiro (`file_type_name`), ler o registo nas duas vistas e carregar a hive de um utilizador (`reg`), os ícones dos programas (`icon`), o SID do utilizador (`user_sid`); nos dois, os processos a correr (`procs`: lista, linha de comando e pasta, fechar, terminar, suspender, retomar, lançar de novo com o mesmo pai, logo com os seus direitos, nunca mais; `company` pela informação de versão; de quem é um processo, pelo utilizador da sessão mesmo quando elevado com outra conta, `other_account`; usado pelo rpause e pelo `update --restart` do rscoop-cli); em Windows, os serviços (`services`: lista com o processo e a linha de comando, os ativos que precisam de um, parar, pausar, retomar e iniciar, esperando por cada um; usado pelo rpause); no Windows, o teclado (`keys`: um hook de baixo nível do teclado e do rato num fio próprio, que pode engolir teclas, teclas e texto enviados com `SendInput` e marcados como da própria aplicação, a janela da frente e o seu estado, a tecla de um carácter no layout dessa janela; usado pelo rkeys); em Linux: diálogos zenity/kdialog, instância única por socket Unix, ícone StatusNotifierItem (com um menu da própria aplicação: `Shell::with_items`) | rt-core, windows-sys / arboard, ksni, libc |
| `rt-ops` | Apagar de vez e mover para outro disco em vários fios, os que o disco aguenta (`media`), com progresso e forma de parar; as ligações nunca são seguidas. `guard`: as pastas do sistema e dos utilizadores, que o rsize recusa eliminar | windows-sys / libc |
| `rt-scan` | Leitura de uma árvore de pastas da forma mais rápida que houver: o índice do Everything, a tabela do NTFS lida diretamente, ou pasta a pasta (`scan_with`), tirando da última leitura o que não mudou (`keep_readings`, `journal`, `reading`); a árvore compacta onde fica (`model`), os discos e o espaço do volume de uma pasta (`volumes`), tamanhos e datas como se mostram (`format`) | rt-core, rt-sys, windows-sys / libc |
| `rt-scoop` | Uma instalação do Scoop lida como o Scoop a lê: raízes e configuração (`install`), manifestos e regras de arquitetura (`manifest`), `Compare-Version` (`version`), buckets (`buckets`), aplicações instaladas e o seu estado (`apps`), do que se escreve até ao manifesto e às dependências (`resolve`); e o que uma aplicação instalada põe à sua volta: shims (`shims`), `current`, `persist` e módulos (`links`), variáveis de ambiente (`env`), atalhos do menu Iniciar (`shortcuts`), o registo e os processos (`system`), os scripts dos manifestos corridos pelo código do próprio Scoop (`hooks`) | rt-core, rt-sys |
| `rt-ui` | A base da janela: criar a janela e a superfície (`window`), o tema da barra de título e dos menus, teclado e rato dos menus desenhados (`menus`), o painel de mensagem do Acerca, atalhos e ajuda, e perguntas com dois botões ou mais (`Message`), os diálogos Abrir, Guardar e Pasta (`files`), a escolha do tipo de letra (`font`), o diálogo Imprimir (`printing`, Windows), o modo residente em Linux (`resident`), o menu do Explorador nas pastas (`explorer`), os controlos das páginas de definições: botões, caixas de escolha, campos de texto, `steppers` (`controls`), e a barra de botões rápidos por baixo dos menus (`toolbar`: a aplicação dá os comandos, os ícones e os nomes; o ícone sobre o nome ou sozinho) | rt-core, rt-gfx, rt-sys, winit, softbuffer |
| `rt-syntax` | Definições de linguagens e um lexer linha a linha para o realce de sintaxe | nada |
| `rt-build` | Ajuda para o `build.rs`: ícone, versão e manifesto no executável de Windows | tiny-skia |

As versões para Linux incluem sempre X11 e Wayland: o mesmo executável funciona
nos dois.

## O que fica em cada aplicação

- O seu `Shell` e o ciclo de eventos (`main.rs`): o que cada comando faz, as
  suas teclas e o rato. A janela é criada com o `rt_ui::window`.
- Os ecrãs, as cores do tema e o ícone (`ui/appicon.rs`). As páginas de
  definições usam o `rt_ui::controls` (rwall); o rcalc e o rpad mantêm os seus
  controlos, com foco do teclado e nós para leitores de ecrã.
- A tabela de traduções (`src/i18n/strings.txt`). Os textos usados pelos crates
  (botões dos diálogos, erros das definições) estão em `rt-core/src/strings.txt`,
  procurados depois da tabela da aplicação.
- Módulos pequenos que dão aos crates a identidade da aplicação: nome, ficheiro de
  definições, tipos de ficheiro, etiqueta `WM_COPYDATA`.

## Começar uma ferramenta nova

1. Criar `apps/<nome>/` com um `Cargo.toml` que dependa dos crates de que precisa
   (caminhos `../../crates/rt-*`), mais winit, softbuffer e tiny-skia, com as
   features de Linux das outras aplicações (`x11`, `wayland`, ...). O rcalc é o
   exemplo mais pequeno; o rsize, o mais recente, com menus e sem modo residente.
2. `build.rs`: incluir `src/ui/appicon.rs` e chamar
   `rt_build::windows_resources(&rt_build::Resources { name, description, icon, icon_source, manifest })`.
3. Traduções: um `Catalog` sobre o `strings.txt`, instalado antes da primeira procura:

   ```rust
   static TABLE: rt_core::i18n::Catalog = rt_core::i18n::Catalog::new(include_str!("strings.txt"), '\t');
   rt_core::i18n::install(&TABLE);
   rt_core::i18n::set_lang(rt_sys::system_lang());
   ```

   O `rt_core::i18n::check_table` e o `record_misses` ajudam a escrever os testes
   que garantem que todos os textos estão traduzidos.
4. Definições: `rt_core::store::Location::detect(Place { app, file, file_marks_portable })`.
5. Janela e desenho: `rt_ui::window::create(el, attrs, nome)` dá a janela e a
   superfície (e também `icon`, `theme`, `apply_theme`, `remember_size`).
   Desenhar cada imagem num `rt_gfx::Gfx` e mostrá-la com
   `rt_ui::window::present`. Controlos: `rt_ui::controls::Painter` com o tipo de
   clique da aplicação, e `Palette::new(escuro, acento)`.
6. Menus: descrevê-los uma vez como `rt_core::menu::Tree<Command>` e implementar
   `MenuCommand` para o tipo dos comandos. Em Windows, o `rt_sys::win::menu::MenuBar`
   mostra-os de forma nativa (`rt_ui::window::menu_theme` para o modo escuro); em
   Linux, o `rt_gfx::menu::Menu` desenha-os e o `rt_ui::menus` transforma teclas e
   cliques num `Step` (abrir um menu, correr um comando, redesenhar). O
   `menu_step` do rsize serve de modelo.
7. Mensagens: `rt_ui::Message::new(título, texto)` para o Acerca, os atalhos de
   teclado e o `--help` sem consola.
8. Sistema: `rt_sys::win::subclass` na janela principal (Windows) ou
   `rt_ui::resident::start` (Linux) para a instância única e o ícone de
   notificação; `rt_ui::explorer` para um verbo nas pastas do Explorador.

O `./dev.ps1 test --workspace` também corre os testes dos crates.
