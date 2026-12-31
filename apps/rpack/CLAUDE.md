# rpack — arquivador portátil em Rust

Navegador de ficheiros que cria arquivos 7z, zip e tar (com os compressores), abre arquivos zip, 7z, rar, tar, cab, iso, wim, dmg, zpaq, cpio, rpm, deb, arj, lzh, ace, arc e zoo e ficheiros comprimidos
inteiros (gzip, bzip2, xz, lzma, lzip, zstd, lz4, brotli, LZ5, Lizard, lzop, compress), mostra-os pasta a pasta, testa-os e extrai tudo ou parte (um arquivo ou vários), e calcula hashes
(CRC-32, CRC-64, XXH64, MD5, SHA-1, SHA-2, SHA3-256, BLAKE2sp, BLAKE3). Um único executável (10,6 MB em Windows, 15,7 MB em Linux), sem rede nem telemetria.
Funcionalidades, atalhos e limitações estão no `README.md`. Limite de tamanho: 20 MB (utilizador, 2026-12-29; medir depois de cada biblioteca nova).

## Comandos

```powershell
./dev.ps1 build --release -p rpack
./dev.ps1 test -p rpack         # 77 testes
./dev.ps1 clippy -p rpack --all-targets
./dev.ps1 test -p rpack --lib screenshots '--' --ignored   # páginas em apps/rpack/target/screens/*.png
```

Correm na raiz do repositório. Saída: `target\release\rpack.exe`. Perfil `release` (desenrola): um descodificador
que entre em pânico com um arquivo danificado termina a tarefa (`catch_unwind` em `Shell::start` →
`UserEvent::Failed`), não o programa.

## Arquitetura (`src/`)

- `archive/` — o modelo comum: `Listing` (formato, `Entry` com caminho `/`, `Kind`, tamanhos, data, método, CRC,
  modo, ligação), `open` (lista) e `each` (lê o conteúdo das entradas pedidas, pela ordem do arquivo, para
  `extract` e `test`). `Meter`: contadores atómicos (lido do arquivo, escrito, entradas, a atual) que a janela lê
  enquanto a tarefa corre, e o pedido de parar. `Metered` lê o ficheiro contando e devolve o erro `Stop` quando
  pedem para parar (não `Interrupted`, que os leitores repetem para sempre); `open`/`each` transformam qualquer
  erro depois de parar em `Error::Stopped`.
  - `detect.rs` — o formato pelos primeiros bytes (zip, marcas dos compressores, cabeçalho tar com `ustar` ou soma
    certa); lzma e brotli pela extensão. Desconhecido: tenta zip (autoextraíveis).
  - `codec.rs` — `Codec`, os descodificadores (fluxos concatenados lidos como um; zstd com janela até 2^31) e o
    tamanho do conteúdo quando o fluxo o guarda (gzip ISIZE, índice xz, cabeçalho lzma/zstd/lz4, fim dos membros
    lzip). `inner_name`: `a.txt.gz` → `a.txt`.
  - `zip.rs` — crate `zip` (sem as features por omissão). Nomes de métodos pelo número do formato
    (`code` com `#[allow(deprecated)]`). Datas DOS em hora local (`rt_scan::format::day_start`).
  - `sevenz.rs` — 7z (`sevenz-rust2`); `each` liga as entradas pelo nome (fila por nome para
    repetidos); um bloco sólido lê-se desde o início. Os métodos que o crate não tem (LZ5, Lizard, Deflate64; com
    BCJ, Delta ou BCJ2) são descodificados aqui (`ours`, `decode`, `decode_bcj2`). O crate não mostra as ligações
    entre os fluxos do BCJ2: assume-se a disposição que o 7-Zip escreve sempre (LZMA saltos, LZMA chamadas,
    principal, BCJ2; fluxos principal, códigos, chamadas, saltos) e o CRC de cada ficheiro confirma.
  - `lizard.rs`, `huffman0.rs`, `streams.rs` (2026-12-29, código próprio) — LZ5 e Lizard (com o huff0/FSE do Lizard),
    `.Z`, lzop (`lzokay-native`), e as tramas "a saltar" que o 7-Zip ZS põe em lz4, lz5, liz e brotli.
  - `unix.rs` (cpio, rpm, ar/deb), `disc.rs` (ISO 9660, Joliet, Rock Ridge, UDF), `wim.rs` com `xpress.rs` (XPRESS e
    LZX) e `lzms.rs` (LZMS, 2026-12-29, código próprio pela descrição do wimlib; blocos sólidos dos `.esd`, lidos pela
    ordem em que lá estão para descodificar cada bocado uma vez; imagens divididas dão `Unsupported`): código próprio. `old.rs` — cab, lzh, arj, arc, zoo e ace pelo
    crate `unarc-rs` (MIT/Apache-2.0; é ele que pede o Rust 1.95). `sets.rs` (2026-12-29) — os conjuntos: `volumes` (nomes e marcas no
    arj e no ace; o cab diz os nomes, e o `anterior` pode saltar cabinets), `Rest` (dá os volumes seguintes à biblioteca,
    que os conta mal quando se saltam ficheiros), `ace` (os volumes como um só fluxo) e `cab` (o conjunto como um só
    cabinet virtual, juntando o bloco partido entre dois).
  - `zpaq.rs` e `zpaql.rs` (2026-12-29, código próprio pelo `libzpaq`, de domínio público) — `zpaql`: um bloco (modelos,
    descodificador aritmético, máquina ZPAQL interpretada, de propósito sem gerar código em memória; 1,9 vezes o tempo do
    original por fio). `zpaq`: o índice com versões (só a última), os fluxos, a cifra (scrypt e AES em contador) e os blocos
    descodificados em vários fios pela ordem em que são precisos. Rejeitados: `zpaq_rs` (C++ com JIT) e `omnizip-zpaq`
    (outro formato). Um `.zpaq` sem marca é tomado por encriptado.
  - `dmg.rs` (2026-12-29) — o invólucro é nosso (trailer `koly`, mapas `mish` no XML, ADC; o `udif` traria um segundo `bzip2` e o
    `plist`), lido aos bocados a pedido (`Image`, `Window`); os volumes pelos crates `hfsplus` e `apfs` (MIT). As ligações
    fixas do HFS+ são resolvidas aqui (o crate mostra-as como ficheiros vazios). A soma do ficheiro só é vista quando se
    lê tudo. Só foi experimentado com imagens feitas por nós e conferidas com o 7-Zip ZS: nenhuma vinha de um Mac.
  - `more_tests.rs` com `tests/data/` (arquivos pequenos de conteúdo gerado; a origem está no `README.md` de lá);
    `damage_never_panics` estraga-os todos. `RPACK_SAMPLES=<pasta>` (e `RPACK_SOURCE=<originais>`) com
    `--ignored samples_corpus` lê arquivos verdadeiros. Extensões: `archive::EXTENSIONS`; o `--associate` inclui o
    `.iso` (pedido do utilizador, 2026-12-29; o Windows continua a montá-lo com Abrir com › Explorador do Windows).
  - `rar.rs` (2026-12-29) — crate `rars` (Rust puro, Apache-2.0), sem as features por omissão: só ler. Escolhido em vez do `unrar` (código da RARLAB) e do `rarchive` depois de comparar 257
    arquivos com o 7-Zip: leu todos os que ele lê, sem um único pânico. Os volumes juntam-se por `volumes` (abre-se
    qualquer parte; `archive::one_per_set` evita extrair o mesmo conjunto várias vezes). O `rars` empurra os dados
    para escritores e o resto do rpack lê-os: `each` descodifica num fio e passa os bocados por um canal curto
    (`Piece`). Sólidos e conjuntos: os não pedidos são descodificados para o nada; nos outros nem são lidos. Os testes
    criam os arquivos com a feature `write` do mesmo crate (só `dev-dependencies`); `RPACK_RAR=<pasta>` com
    `--ignored rar_corpus` testa arquivos verdadeiros. Compilado para tamanho (`Cargo.toml` da raiz).
  - `tar.rs` — crate `tar`, simples ou dentro de um codec; `each` para depois da última entrada pedida.
- Palavras-passe (2026-12-29): vão no `Meter` (`with_password`), que já chega a todos os leitores. `Error::Password`
  (falta) e `WrongPassword`; dados sem sentido numa entrada encriptada são `WrongPassword` (`Entry::why`).
  `archive::check_password` experimenta uma entrada (até 1 MB) antes de `extract`, `test` e `hash::entries` fazerem
  seja o que for. `aes7z.rs`: AES dos blocos 7z descodificados aqui. Na janela: `App::ask` (a pergunta), `Locked` (o
  trabalho a repetir com a palavra-passe), `Shell::password` (só do arquivo aberto, nunca gravada: `Spec::password`
  fica fora das definições). Criar: AES-256; 7z sempre com os nomes encriptados; no zip só ASCII, como o 7-Zip. Com
  cifra, o Brotli vai pelo nosso escritor, em tramas (o `sevenz-rust2` não acaba o fluxo). `RPACK_PASSWORD` com
  `samples_corpus` lê arquivos verdadeiros.
- `extract.rs` — `safe_path` (sem `..`, letras de disco, raiz; nomes que o Windows recusa mudados, `CON` → `_CON`),
  `Job` (destino, máscara de entradas, `strip` = pasta mostrada, `Overwrite`), `extract` e `test` → `Report`.
  Ligações e "outros" nunca são extraídos (contados em `left_out`). Erro a ler uma entrada: apaga o ficheiro a meio
  e regista; erro a escrever (disco cheio): para tudo. Tar comprimido que parte a meio: o feito fica e a quebra é
  mais um erro (`broken_stream`).
- `create.rs` — `Kind` (7z, zip, tar, tar.<codec>, um ficheiro comprimido), `Level` (Store…Ultra → 0–9, zstd 1–19),
  `ZipMethod`, `Spec`; `gather` (ficheiros e pastas, nomes a partir da pasta onde estão, ligações de fora),
  `suggested_name`, `create` (escreve `.<nome>.rpack-part` e só no fim muda o nome; parar ou erro apagam).
  7z: `SevenMethod` (2026-11-14, pedido do utilizador: escolher o método dentro do formato) LZMA2 com fios
  (`from_level_mt`), LZMA, BZip2, PPMd, Zstandard, Brotli, e LZ4, LZ5 e Lizard por `create/seven.rs`, o nosso escritor de 7z (o `sevenz-rust2` não escreve os dois últimos e dá ao LZ4 3 bytes de propriedades, quando o 7-Zip ZS só aceita 5); compressores de LZ5 e Lizard no crate `rt-lizard` (C original, BSD) (`settings` `seven_method`; a janela mostra os métodos do zip ou do 7z
  por `view::method_labels`), sólido em blocos de 256 MB (`Lazy` abre cada ficheiro na sua vez); xz com
  `XzWriterMt` (precisa de `block_size`). Só de leitura: lzma, lzop e `.Z`. `RPACK_MADE=<pasta>` e
  `RPACK_SOURCE=<pasta>` com `--ignored made_for_others` faz arquivos para outro programa verificar (o `7z.exe` do 7-Zip ZS).
- `hash.rs` — `Algo` (11 hashes), `Hasher` (todos de uma vez, cada ficheiro lido uma vez; CRC-64 = CRC_64_XZ),
  `disk` (ficheiros e pastas, recursivo), `entries` (dentro de um arquivo), `sum_file` (formato `hash *nome`).
  Valores de referência nos testes. Por isso o `Cargo.toml` da raiz já não compila sha2, md-5 e brotli-decompressor
  para tamanho.
- Colunas (2026-12-04): `Col` (23; `CHOICES`, `IN_ARCHIVE`, `IN_FOLDER`), `Columns` (escolha em `settings.ini`:
  `columns_archive`, `columns_folder`; sem escolha = as de sempre mais, num arquivo, as que têm dados: `has_data`),
  `Entry` com datas, dono, modo, ligações, características e comentário (tar GNU; zip: extra fields, só até 5000
  entradas; 7z). Pasta no disco: criado, `descript.ion`, contagem recursiva num fio (`count_inside`,
  `UserEvent::Counts`). Ver › Colunas e botão direito no cabeçalho (`Command::Column`).
- Menu do Explorador (2026-12-04, Windows, HKCU, sem DLL): `shellmenu.rs` (`Action` e as entradas), registado por
  `--register` (`assoc::register` + `shellmenu::register`, por `rt_sys::win::assoc::register_menu`:
  `ExtendedSubCommandsKey` com `rpack.menu.archive` nas extensões, `rpack.menu.any` em `*` e `Directory`,
  `rpack.menu.hash`). Cada entrada corre `rpack --do <ação> "%1"`: o Explorador lança um processo por ficheiro; o
  primeiro (`rt_sys::win::single_start`) fica a ser o rpack, os outros passam o ficheiro por `hand_off` com a ação à
  frente (`BATCH_MARK`, um caminho `\\?\` para o `absolute` o deixar em paz), e ele junta (`gather`, 500 ms de
  sossego, espera se está ocupado) e faz (`run_batch`: mostra a pasta, seleciona os ficheiros e usa os comandos de
  sempre). `hash-file`/`hash-check` usam `after_hash`; o email faz um zip em `%TEMP%\rpack-<pid>\mail` e abre-o com
  `rt_sys::win::mail::compose` (Simple MAPI). Nomes como `nome.7z` não cabem nas entradas (precisaria de uma DLL).
- `tree.rs` — pastas a partir dos caminhos (`Node`: pastas, ficheiros, entrada própria, totais), `trail`,
  `mark_below`, `single_top` (tudo numa pasta → extrair ao lado do arquivo).
- `app.rs` — estado sem janela: `Place` (discos, pasta no disco, dentro do arquivo), `DiskItem`, arquivo aberto
  (`Opened`) e pasta dele, `Row` (Up, Dir, File, Disk) ordenadas (pastas primeiro; colunas por lugar), `trail`
  (caminho de Este PC até à pasta do arquivo), `up_target` (da raiz do arquivo volta à pasta dele), seleção,
  destino (`dest_for`: pasta com o nome do arquivo, ou ao lado se trouxer pasta própria; `stem` tira `.tar.gz`),
  `job`, `wanted`, `Busy` (tarefa, `Meter`, total, por bytes lidos ou escritos).
- `extract.rs` também tem `extract_each`/`test_each`: vários arquivos selecionados numa pasta, cada um no seu lugar
  (`EachDest`: ao lado com nome inteligente, aqui, numa pasta com o nome, numa pasta escolhida).
- `AddForm` (em `app.rs`): a janela "Adicionar ao arquivo" (nome com cursor, pasta, formato, nível, método zip,
  sólido, cada um à parte); o nome sugerido é sempre livre (`free_path`), e o destino nunca é um dos ficheiros a
  comprimir.
- Menus: `commands::disk_menu` (botão direito no disco, com nomes reais em `M::Dyn`) e `item_menu` (dentro do
  arquivo); no Windows com submenus por `rt_sys::win::menu::popup_at_pointer`.
- `ui/view.rs` — duas páginas (navegador com caminho, lista, barra Hashes/Testar/Extrair; trabalho com barra de
  progresso) e `Layout` para os cliques. `type_name`: o nome do tipo de ficheiro do Windows, guardado por extensão.
- `main.rs` (com `input.rs`, `menus.rs`, `render.rs`; base da janela, menus desenhados e mensagem do `rt-ui`) —
  tarefas em fios (`start`, eventos com geração), discos lidos num fio (`load_drives`), abrir um ficheiro da lista
  (extraído para `%TEMP%\rpack-<pid>\<n>`, apagado ao sair), hashes (Ctrl+C na mensagem copia todos;
  `dialog_copy`), arranque na última pasta (`settings.folder`), na pasta do utilizador ou nos discos. Modo residente
  (`--tray`, 2026-11-14): outro arranque passa o arquivo ou a pasta (`hand_off`, `open_given`); mostrar sem nada lê
  outra vez a pasta; Ficheiro › Iniciar com o Windows (`rt_sys::autostart`).
- Barra de ferramentas (2026-12-31, pedido do utilizador, como no 7-Zip): `rt_ui::toolbar` com o aspeto `Large`; os botões em
  `commands::toolbar` (o `enabled` do `Shell`), `Hot::Tool`; o botão Hashes abre o menu das hashes por baixo dele.
  Ver › Barra de ferramentas (`settings` `toolbar`, ligada por omissão).
- `i18n/strings.txt` — traduções (10 línguas).

## Fases

1. Feito (2026-11-12): ler, testar e extrair zip, tar e os 8 compressores; navegação, seleção, destino,
   o que fazer a ficheiros existentes. Depois de o utilizador experimentar: navegador de ficheiros em vez da
   página inicial (como o 7-Zip, o PeaZip, o NanaZip), extrair e testar vários arquivos, e 11 hashes. Depois:
   ler 7z, criar arquivos (janela Adicionar, Adicionar a "x.7z"/"x.zip", cada um à parte), menu do botão direito
   completo, Mostrar no Explorador, Copiar caminho, Mover para a Reciclagem.
2. Feito (2026-12-29): criar 7z e zip com AES, ficheiros comprimidos; janela "Adicionar ao arquivo"; palavras-passe para ler.
3. Feito (2026-12-29), só leitura: rar, iso, cab, wim, cpio, rpm, deb, formatos antigos, lzop, LZ5, Lizard, métodos
   extra no 7z como o 7-Zip ZS.
4. Feito (2026-12-29): LZMS, conjuntos arj, ace e cab, zpaq, dmg. Fora de propósito: pea e a família paq.
5. Menu do Explorador (feito, 2026-12-04), arrastar para fora, linha de comandos (`x`, `a`, `t`).

## Regras

- Nada é escrito fora do destino: todos os caminhos passam por `safe_path`; ligações não são extraídas.
- Um ficheiro nunca fica escrito a meio (erro ou parar → apagado).
- Qualquer string visível nova precisa de linha completa em `strings.txt`; teclas de acesso diferentes dentro de
  cada menu em todas as línguas (teste `access_keys_differ_within_each_menu`).
- `README.md` e `README.pt.md` são atualizados em conjunto.

## Git

Faz parte do monorepo `rust-tools`: ver o `CLAUDE.md` da raiz.
