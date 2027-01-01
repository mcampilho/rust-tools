# rpad

Um editor de texto e código para Windows e [Linux](#linux), portátil,
escrito em Rust. O `rpad.exe` é um único executável de cerca de 5 MB, sem instalador, sem
runtime e sem DLL além das que vêm com o Windows. Não tem
telemetria e só se liga à rede quando escolhes Ajuda › Procurar atualizações (GitHub).

O rpad inspira-se nos editores de texto clássicos do Windows (separadores,
codificações e fins de linha, procura e substituição, ferramentas de texto,
ajudas para XML), mas o código, o ícone e os gráficos são próprios.

[English version](README.md)

O rpad faz parte do [rust-tools](../../README.pt.md). Os comandos abaixo correm
na raiz do repositório.

## Compilar

Requisitos: Rust 1.88+ com o alvo MSVC (`x86_64-pc-windows-msvc`) e as MSVC Build
Tools (linker e `rc.exe`).

```powershell
# Com as Build Tools no PATH (uma "Developer PowerShell"):
cargo build --profile release-small -p rpad

# Ou com Build Tools portáteis: o dev.ps1 carrega primeiro o ambiente de
# $env:RUST_TOOLS_MSVC_ENV, ou de \Portable\Tools\dev\msvc nos discos E: ou D:.
./dev.ps1 build --profile release-small -p rpad
./dev.ps1 test -p rpad
./dev.ps1 clippy -p rpad --all-targets
```

O resultado é `target\release-small\rpad.exe`. O perfil `release-small` (ver o
`Cargo.toml` da raiz) aborta em pânicos, o que torna o executável cerca de 20% mais
pequeno; a recuperação após falha não depende disso. A biblioteca C é ligada
estaticamente (`.cargo/config.toml`), e o ícone, a informação de versão e o
manifesto da aplicação são embebidos pelo `build.rs`. O manifesto ativa os Common
Controls 6, a consciência de DPI por monitor v2 e os caminhos longos.

## Executar

```
rpad [--tray] [--new-window] [ficheiros...]
rpad --register | --associate | --unregister
```

`rpad --help` escreve as opções na consola onde foi escrito; arrancado sem
consola (do Executar, por exemplo), o rpad abre e mostra-as na sua janela.

- Os ficheiros indicados na linha de comandos abrem em separadores. Um ficheiro
  que ainda não exista abre como separador vazio e só é criado ao guardar.
- `ficheiro:linha`, `ficheiro:linha:coluna` e `ficheiro(linha,coluna)`, como os
  compiladores escrevem, abrem o ficheiro nesse sítio: `rpad src\main.rs:120:8`.
- Por omissão, uma segunda chamada ao `rpad` passa os ficheiros à janela que já
  está aberta (Ferramentas › Preferências › Abrir ficheiros na janela existente).
  `--new-window` arranca uma janela separada.
- Arrasta ficheiros para a janela para os abrir.

### Modo residente (`--tray`)

`rpad --tray` arranca o rpad escondido na área de notificação, para acesso
imediato:

- Clicar no ícone, ou voltar a arrancar o `rpad` (com ou sem ficheiros), mostra a
  janela de imediato; os ficheiros abrem nela.
- Fechar a janela (ou o último separador, quando está configurado para fechar a
  janela) apenas a esconde. Os documentos abertos, mesmo os não guardados, ficam
  como estão, e os dados de recuperação e as definições são escritos ao esconder.
- Para sair, usa o menu do ícone (botão direito › Sair) ou Ficheiro › Sair. Aplicam-se
  as regras habituais: com a recuperação ligada, o texto não guardado fica para o
  próximo arranque; com a recuperação desligada, o rpad pergunta o que fazer aos
  documentos não guardados.
- Escondido, o rpad usa cerca de 20-30 MB e nenhum CPU.

**Ficheiro › Integração com o Windows › Iniciar com o Windows** (Ferramentas ›
Preferências › Iniciar ao entrar na sessão, em Linux) arranca-o assim com a sessão, só para o utilizador
atual (a chave Run, ou `~/.config/autostart/rpad.desktop`); escolhê-lo outra vez
desliga-o. Fica escondido mesmo quando a janela ficou maximizada da última vez.

### Integração com o Explorador

Ficheiro › Integração com o Windows, ou a linha de comandos. Tudo é escrito só
para o utilizador atual (sem direitos de administrador) e aponta para o
`rpad.exe` de onde o corres:

- *Menu de contexto do Explorador* / `--register`: acrescenta "Editar com o rpad"
  ao menu do botão direito dos ficheiros de texto, Markdown, configuração (`.ini`,
  `.inf`, `.url`, `.toml`, `.json`, `.jsonl`, `.yaml`, `.env`, `.properties`, `.reg`...), texto (`.nfo`, `.rst`,
  `.adoc`, `.tex`, `.rtf`, `.srt`, `.vtt`, `.ics`, `.vcf`, `.csv`, `.tsv`), XML (`.html`, `.svg`) e código (`.rs`, `.py`, `.js`,
  `.c`, `.cs`, `.php`, `.rb`, `.lua`, `.ps1`, `.sh`...), e o rpad à lista "Abrir com". Desmarcá-lo (ou
  `--unregister`) tira tudo o que o rpad acrescentou, incluindo as predefinições, e
  repõe as anteriores.
- *Definir como editor predefinido* abre um painel com todos os tipos e o programa
  que abre cada um agora. Marca os tipos que o rpad deve abrir e carrega em
  **Aplicar**: o rpad passa a ser a predefinição deles (e fica registado nas
  Aplicações predefinidas do Windows); um tipo desmarcado volta ao programa
  anterior. O Windows protege as predefinições que escolheste (marcadas "escolha
  sua") e o rpad nunca as altera: o botão **Abrir com…** de um tipo abre a janela do
  próprio Windows, onde escolhes o rpad e "Sempre". **Aplicações predefinidas…**
  abre as Definições do Windows. O `--associate` faz o mesmo para todos os tipos
  menos o `.url` (um duplo clique num atalho de Internet deve abrir o navegador).
  O `.bat` e o `.cmd` executam-se ao abrir, por isso o rpad nunca é o programa
  predefinido deles (ficam só com a entrada do botão direito); uma versão anterior
  fazia-o, e o Aplicar (ou o `--associate`) devolve-os agora ao Windows.

Se moveres o `rpad.exe`, o item do menu aparece desmarcado; marca-o de novo para
as entradas apontarem para o novo local.

### Substituir o Bloco de Notas do Windows

Duas maneiras, ambas em Ficheiro › Integração com o Windows:

- *Substituir o Bloco de Notas do Windows* é a leve: **só para o utilizador atual,
  sem direitos de administrador**. Põe o valor predefinido de
  `HKCU\…\App Paths\notepad.exe` a apontar para o `rpad.exe`, que é onde o Windows
  procura primeiro quando algo pede à shell para abrir «notepad»: Win+R, o menu
  Iniciar e o «abrir com o Bloco de Notas» da maior parte dos programas. Um
  programa que arranque o `C:\Windows\notepad.exe` pelo caminho, e a linha de
  comandos, continuam a obter o Bloco de Notas. Escolhê-lo outra vez devolve o
  Bloco de Notas (o `--unregister` também). É um registo simples por utilizador,
  do género com que os antivírus não se importam.
- *Substituir o Bloco de Notas para todos os programas (Administrador)* apanha
  esses também, como o Notepad3 e o Notepad++. É uma definição **da máquina** (a
  chave Image File Execution Options do `notepad.exe` em HKLM, vistas de 64 e 32
  bits), por isso o Windows pede direitos de administrador (arranca-se uma cópia
  do rpad para isso: `--replace-notepad`) e o rpad pede primeiro a tua confirmação.
  **Os antivírus com vigilância de comportamento podem bloqueá-la**: é uma técnica
  que o malware também usa e o rpad não está assinado (o Advanced Threat Defense
  do Bitdefender bloqueou-a e pôs o `rpad.exe` em quarentena; precisa de uma
  exceção). Usa a leve, a menos que precises desta.

A linha de comandos do Bloco de Notas é entendida nas duas: as opções (`/p`…) são
ignoradas, o resto da linha é o ficheiro (com espaços e tudo), um nome sem
extensão abre `nome.txt` se existir, e um ficheiro que não existe abre como um
separador vazio para o criar. Escolher um item outra vez (ou `--restore-notepad`
no da máquina, que também pede direitos) devolve o Bloco de Notas e tira a chave;
a definição de outro editor nunca é tocada. Se moveres ou apagares o `rpad.exe`,
**o Bloco de Notas deixa de arrancar por aí** (com a da máquina, de todo) até o
restaurares ou escolheres o item outra vez a partir do novo local.

### Idioma da interface

A interface existe em alemão (de-DE), inglês (en-GB, en-US), espanhol (es-ES),
francês (fr-FR), italiano (it-IT), japonês (ja-JP), português (pt-BR, pt-PT) e
chinês simplificado (zh-CN). Por omissão segue o idioma de apresentação do Windows
(os restantes idiomas usam inglês); Ver › Idioma da interface muda-o de imediato,
incluindo os menus.

### Modo portátil e dados

As definições, a sessão, os ficheiros de recuperação após falha, o histórico local,
os excertos, as macros e os atalhos de teclado ficam em `%APPDATA%\rpad`. Para manter tudo ao lado do executável
(numa pen USB, por exemplo), cria um ficheiro vazio chamado `rpad.portable` ao lado
do `rpad.exe`. Não são precisos direitos de administrador nem escritas no registo.
O registo só é lido, para a lista de tipos de letra, o tema e a cor de destaque, a
não ser que ligues a integração com o Explorador.

Se o `settings.ini` estiver danificado, os valores inválidos voltam aos valores por
omissão. Se a pasta de dados não puder ser escrita, o rpad funciona na mesma e
mostra um aviso.

## Linux

O pacote para Linux é um `tar.gz` com o binário `rpad`. Funciona em X11 e Wayland e
precisa da glibc 2.34 ou mais recente (Ubuntu 22.04, Debian 12, Fedora 35).

- **Bibliotecas.** Carrega as bibliotecas gráficas ao arrancar, e qualquer ambiente de
  trabalho as tem: `libwayland-client` e `libxkbcommon` em Wayland, `libX11`,
  `libxcursor`, `libxkbcommon` e `libxkbcommon-x11` em X11. Se em X11 parar com um
  erro sobre `libxkbcommon-x11.so`, instala o pacote `libxkbcommon-x11-0`.
- **Diálogos.** Abrir, Guardar, a pasta, o tipo de letra e as perguntas são desenhados na
  janela, como no Windows. Só uma pergunta feita com a janela escondida (sair pela área de
  notificação com documentos por guardar e a recuperação desligada) usa o `zenity` ou o `kdialog`.
- **Menus.** São desenhados na janela, com os mesmos itens, teclas de acesso e atalhos.
  Abrem com Alt+letra ou F10.
- **Tipos de letra.** Usa DejaVu, Noto ou Liberation, em `/usr/share/fonts`,
  `/usr/local/share/fonts`, `~/.local/share/fonts` ou `~/.fonts`. A escolha do tipo de
  letra usa o fontconfig (`fc-list`, `fc-match`). A barra de ferramentas mostra texto,
  porque o tipo de letra dos ícones é do Windows. O japonês e o chinês precisam de Noto
  Sans CJK, WenQuanYi Zen Hei ou Droid Sans Fallback.
- **Clipboard.** O texto copiado fica no rpad até um gestor de Clipboard o guardar, por
  isso pode perder-se ao fechar o rpad num ambiente sem esse gestor.
- **Área de notificação.** O `--tray` usa StatusNotifierItem, como no KDE, Xfce,
  Cinnamon e outros. O GNOME precisa da extensão AppIndicator. Sem anfitrião para o
  ícone, o `--tray` é ignorado e o rpad abre como uma janela normal. Como o Wayland não
  esconde janelas, em modo residente a janela é fechada e criada de novo; os documentos
  continuam abertos.
- **Ficheiros.** Os documentos novos usam LF. Guardar segue ligações simbólicas e
  recusa um ficheiro sem permissão de escrita, mesmo que a pasta a tenha. As definições
  ficam em `~/.config/rpad`. A codificação antiga assumida ao abrir é Windows-1252.
- **Tema e idioma.** "Sistema" lê as definições do GNOME ao arrancar e não acompanha
  alterações posteriores. A cor de destaque é a predefinida. O idioma vem de `LC_ALL`,
  `LC_MESSAGES` ou `LANG`.
- **Diferenças.** Largar ficheiros na janela funciona em X11, não em Wayland.
  *Mostrar no gestor de ficheiros* abre a pasta com `xdg-open`.

Verificado no WSL2 em X11: desenho, menus com teclado e rato, menus de contexto, cópia,
Guardar como e Abrir, segundo arranque que passa o ficheiro, e modo residente. O
`zenity` foi substituído por um script de teste, por isso os diálogos reais não foram
vistos, e o `kdialog` não foi executado. O ícone foi testado com um anfitrião simulado.
Em Wayland só foi arrancado, não usado. Um menu demasiado longo para a janela desloca-se,
mas isso não foi experimentado.

## Funcionalidades

**Documentos**
- Separadores com marca de alteração, clique do meio para fechar e menu de contexto;
  a faixa de separadores desloca-se quando há muitos.
- Arrastar um separador muda-o de lugar (ou Ctrl+Shift+PgUp / PgDn), e os que se querem sempre
  podem fixar-se (botão direito › Fixar separador): ficam no início, guardam-se com a sessão, e
  Fechar os outros e Fechar todos deixam-nos abertos.
- Novo, Abrir (seleção múltipla), Guardar, Guardar como, Guardar tudo, Fechar,
  Fechar os outros, Fechar tudo, Reabrir separador fechado (Ctrl+Shift+T),
  Recarregar, Abrir recente (com Limpar), Copiar caminho, Mostrar no Explorador.
- **Imprimir** (Ficheiro › Imprimir, Ctrl+P, Windows): um diálogo de impressão desenhado
  na janela (a impressora, as cópias e as páginas; o Microsoft Print to PDF e o escritor de
  XPS perguntam onde fica o ficheiro com o diálogo Guardar desenhado), e depois o documento é desenhado para o
  papel numa thread própria: cores da sintaxe, números de linha se estiverem
  ligados, linhas compridas quebradas, texto de largura fixa a 10 pt em papel
  branco, o nome do ficheiro e a data em cima e «Página n de N» em baixo. Ainda
  não em Linux.
- Fechar o último separador pode manter um documento vazio ou fechar a janela
  (Ferramentas › Preferências).
- Pergunta sobre alterações não guardadas (Guardar / Não guardar / Cancelar) ao
  fechar um separador, e ao sair com a recuperação desligada.
- **Recuperação após falha / saída rápida** (ligada por omissão, pode ser desligada):
  o texto não guardado é escrito em ficheiros de recuperação 2 segundos depois de
  parar de editar e ao perder o foco, e restaurado no arranque seguinte. A
  recuperação nunca toca nos ficheiros originais.
- Restauro da sessão (separadores abertos, cursor, posição de deslocamento, marcadores).
- **Histórico local** (desligado por omissão): antes de cada gravação é guardada uma
  cópia da versão anterior; Ficheiro › Histórico local abre as versões antigas só
  para leitura.
- Gravação automática opcional quando a janela perde o foco (desligada por omissão).
- Gravação atómica: um ficheiro temporário e `ReplaceFileW`, com escrita direta
  quando a pasta não permite ficheiros temporários.
- Deteta ficheiros alterados ou apagados por outros programas (quando a janela ganha
  o foco), oferece Recarregar / Manter a minha versão, e pergunta antes de sobrepor
  um ficheiro mais recente no disco. Com Ferramentas › Preferências › Recarregar
  ficheiros alterados por outros programas (desligado por omissão), os documentos sem
  alterações por guardar recebem o texto novo sozinhos, verificados a cada 2 segundos;
  os que têm alterações continuam a perguntar.
- **Acompanhar novidades do ficheiro** (menu Ficheiro): para logs. O que outro programa
  acrescenta aparece em cerca de um segundo, e a vista fica no fim enquanto o cursor lá
  estiver. Entretanto o documento não pode ser editado, e um log recomeçado do zero é lido
  de novo. Os ficheiros acima de 256 MB não são acompanhados.
- Os ficheiros só de leitura abrem só para leitura; os ficheiros com conteúdo binário
  (bytes NUL) abrem só para visualização, para não poderem ser danificados. Guardar
  como funciona em ambos.

**Codificações e fins de linha**
- UTF-8, UTF-8 com BOM, UTF-16 LE/BE (com ou sem BOM) e mais 22 páginas de código
  antigas (Windows-125x, ISO-8859-x, KOI8, IBM866, Shift_JIS, EUC-JP, GBK, Big5,
  EUC-KR).
- Deteção: BOM → heurísticas de UTF-16 → UTF-8 válido → página de código do sistema.
  É possível reabrir com outra codificação a qualquer momento.
- O texto nunca é corrompido em silêncio. Se houver bytes que não se conseguem
  descodificar, o documento avisa e pergunta antes de guardar caracteres de
  substituição. Guardar numa codificação que não consegue representar um carácter é
  recusado, com a linha e a coluna do primeiro desses caracteres, e o ficheiro fica
  inalterado.
- CRLF / LF / CR são detetados e preservados; os fins de linha mistos são
  assinalados. A conversão faz-se no menu Formatar ou na barra de estado.

**Edição**
- Anular/refazer com a escrita agrupada em palavras; cada ferramenta ou substituição
  é um só passo de anulação.
- Vários cursores: Ctrl+clique, seleção em coluna com Alt+arrastar, Ctrl+Alt+Cima/Baixo,
  acrescentar a ocorrência seguinte (Ctrl+Alt+D), selecionar todas as ocorrências
  (Ctrl+Shift+L), dividir a seleção em linhas.
- Duplicar, apagar, mover e juntar linhas; aumentar/diminuir indentação; alternar
  comentário; indentação automática atenta aos parênteses; Home inteligente; modo de
  sobreposição.
- Tabulações ou espaços, largura de tabulação 2/4/8 e conversão da indentação nos
  dois sentidos.
- Cada documento mantém a sua indentação: a que o `.editorconfig` indica
  (`indent_style`, `indent_size`, `tab_width`; as outras propriedades não são usadas) ou,
  sem ele, a que o texto já usa; os makefiles e o Go usam tabulações. Escolher outra na barra de
  estado muda só esse documento; onde nada foi detetado, muda a predefinição. Formatar › Avanço
  › Detetar em cada ficheiro desliga isto.
- Os parênteses e as aspas fecham-se sozinhos; escrever o fecho passa por cima dele,
  Backspace apaga os dois e, com texto selecionado, envolvem-no. As aspas só onde a linguagem
  as usa em cadeias de texto, por isso os apóstrofos na prosa ficam como estão (Formatar › Fechar
  parênteses e aspas).
- **Marcadores** (menu Procurar › Marcadores, ou Ctrl+clique no número da linha): acompanham as
  linhas, aparecem na barra de deslocamento e ficam guardados com a sessão. Permitem marcar
  todas as linhas com ocorrências, copiar, cortar ou eliminar as linhas marcadas, ou eliminar
  todas as outras.
- As outras ocorrências da palavra no cursor, ou do texto selecionado, ficam realçadas
  (Ver › Realçar palavras iguais).
- As linhas alteradas ficam assinaladas ao lado do texto: a laranja enquanto diferem do ficheiro, a
  verde depois de guardadas, se mudaram desde que o ficheiro foi aberto. Um traço mostra onde se
  apagaram linhas (Ver › Marcar as linhas alteradas).
- Completar palavras: Ctrl+Espaço mostra as palavras do documento que começam como a do cursor,
  primeiro as mais próximas, e as da linguagem. Em código a lista aparece também ao fim de três
  letras (Formatar › Sugerir palavras ao escrever): Tab aceita a palavra, ou as setas e Enter.
- **Duas vistas** (Ver › 2 vistas, Ctrl+\): lado a lado ou uma sobre a outra, do mesmo documento ou
  de dois. Cada uma mantém o seu lugar e a sua seleção, F6 ou um clique passa para a outra, e a
  barra entre elas pode arrastar-se. O separador escolhido abre na vista em uso. A divisão não fica
  guardada com a sessão.
- Guias de indentação: uma linha ténue em cada nível, em código (Formatar › Avanço › Guias de
  indentação).
- Números de linha, realce da linha atual, marcas de espaços e de fim de linha,
  caracteres de controlo desenhados como símbolos, translineação, régua de linhas
  longas, zoom (Ctrl+roda), escolha do tipo de letra, ecrã inteiro.
- Os caracteres CJK largos e os emoji ocupam duas colunas; as marcas combinatórias
  ligam-se ao carácter anterior.

**Procura**
- Barra de procura e substituição: maiúsculas/minúsculas, palavra inteira, expressão
  regular, na seleção, recomeçar do início, contagem em tempo real ("3 de 12"),
  resultados realçados com marcas na barra de deslocamento e histórico de procuras e
  substituições.
- Substituir tudo mostra uma pré-visualização (contagem, linhas, primeiras alterações)
  e pede confirmação. As substituições com regex aceitam `$1` / `${name}` e `\n`, `\t`.
- Procura nos documentos abertos e em ficheiros (pasta, filtro como `*.rs;*.txt`; ignora
  ficheiros binários, ficheiros acima de 32 MB e pastas como `.git` / `target` /
  `node_modules`; corre em segundo plano e pode ser interrompida). Os resultados
  aparecem num painel; Enter ou um clique salta para lá.
- Mostrar só as linhas que coincidem (Alt+M na barra de procura, ou no menu Procurar), com
  os números de linha verdadeiros. Podem editar-se; fechar a barra volta a mostrar tudo.
- Substituir em ficheiros (Ctrl+Shift+H): primeiro procura, mostra o que encontrou e pergunta. Os
  ficheiros abertos no rpad mudam nos seus separadores, onde se pode anular e guardar; os outros
  mudam no disco, depois de uma cópia de cada um ir para o histórico local. A codificação e os
  fins de linha mantêm-se, e um ficheiro em que não são certos fica como está e aparece
  primeiro na lista.
- Ir para a linha (`linha` ou `linha:coluna`, com pré-visualização ao escrever), ir
  para o parêntese correspondente (Ctrl+B), ir para o símbolo e um painel de estrutura.
- As expressões regulares usam a biblioteca `regex` (tempo linear, sem retrocesso
  catastrófico), com limites de tamanho.

**Sintaxe**
- Realce para Rust, C, C++, C#, Java, JavaScript, TypeScript, Go, Python, PHP, Ruby,
  Lua, Kotlin, Swift, CMake, makefiles, HTML, CSS,
  JSON, XML, Markdown, SQL, Shell, PowerShell, Batch, INI, TOML, YAML, Properties,
  Diff, Log, reStructuredText, AsciiDoc, LaTeX, legendas, iCalendar/vCard, RTF e CSV. A linguagem é detetada pela extensão e pela primeira linha (shebang, `<?xml`),
  e pode ser mudada na barra de estado. Os ficheiros desconhecidos são texto simples.
- Dobragem de código (chavetas, etiquetas, indentação, títulos de Markdown) e realce do
  parêntese correspondente.
- As ligações web e de correio (`http://`, `https://`, `mailto:`, `www.`) aparecem
  sublinhadas; um duplo clique abre-as no navegador (Ctrl+clique continua a juntar um cursor).

**Ferramentas de texto** (menu Ferramentas; seleção ou documento inteiro; tudo anulável)
- Maiúsculas e minúsculas: MAIÚSCULAS, minúsculas, Título, Frase, iNVERTER.
- Linhas: ordenar de forma ascendente/descendente/sem distinção de maiúsculas/natural,
  inverter, remover duplicados, remover linhas vazias, cortar espaços no fim/início,
  acrescentar prefixo/sufixo. Alinhar colunas alinha o que está entre vírgulas, `=`, `|` ou outro
  texto qualquer (ou entre os espaços), sem tocar no que está entre aspas.
- Espaços: tabulações → espaços, espaços iniciais → tabulações.
- Codificar/descodificar: cadeia JSON, entidades XML, codificação percentual de URL,
  Base64.
- JSON: formatar (com a indentação do documento) ou compactar a seleção ou o documento inteiro. Os
  números, as cadeias e os comentários ficam como foram escritos, vários valores seguidos (JSON
  Lines) também, e o que não é JSON é recusado com a linha e a coluna.
- Inserir GUID (menu Editar), um por cursor, e Copiar SHA-256 da seleção (em UTF-8) ou do documento
  tal como seria guardado.
- As alterações a muitas linhas do documento inteiro perguntam primeiro.

**Markdown e XML**
- Painel de pré-visualização de Markdown (desligado por omissão, Ctrl+Shift+M),
  desenhado sem rede. As ligações são mostradas mas nunca abertas; as imagens aparecem
  como o seu texto alternativo e nada é descarregado.
- XML: verificação de boa formação, com a linha e a coluna do primeiro erro; Formatar
  XML reindenta o conteúdo só com elementos e mantém o texto, CDATA, comentários e
  `xml:space="preserve"` exatamente como estão. Recusa tocar em documentos mal
  formados.

**Outros**
- Paleta de comandos (Ctrl+Shift+P) com procura aproximada em todos os comandos.
- **Macros** (Ferramentas › Macros): Ctrl+Shift+R começa e acaba a gravação do que se escreve e dos
  comandos usados, não do rato; F8 reproduz, uma vez, várias ou até ao fim do documento, com um só
  passo para anular em cada documento. Nada é perguntado durante a reprodução: um passo que perguntaria, um erro ou uma
  procura que não encontra nada (ou que recomeça do início, quando se repete) termina-a. As macros
  podem guardar-se com um nome em `macros.txt`, um passo por linha, e correr da paleta de comandos
  ou com teclas próprias.
- Os **atalhos de teclado** podem mudar-se: Ferramentas › Editar atalhos de teclado abre o
  `shortcuts.txt`, que lista todos os comandos. Uma linha como `Ctrl+K = DeleteLine` dá essas teclas
  a um comando, e `Ctrl+D =` tira-as. Conta assim que o ficheiro é guardado no rpad, que avisa das
  linhas que não pode usar.
- Excertos: inserir a partir de uma lista, guardar a seleção como excerto ou editar o
  `snippets.txt`.
- Tema claro, escuro ou do sistema (segue o Windows), cor de destaque do sistema e DPI
  por monitor. No tema escuro, a barra de menus, os menus, os menus de contexto e o
  menu da área de notificação também ficam escuros.
- Dez idiomas de interface (ver acima), que se podem trocar durante a execução.
- **Barra de ferramentas** (Ver › Barra de ferramentas, visível por omissão): botões
  rápidos para Novo, Abrir, Gravar, Gravar tudo, Fechar, Imprimir, Desfazer, Refazer,
  Cortar, Copiar, Colar, Diminuir e Aumentar indentação, Comentar, Localizar,
  Substituir, Ir para a linha e Zoom, e interruptores (premidos enquanto ligados) para
  a quebra de linha, os espaços em branco, os números de linha, o painel de estrutura e
  a pré-visualização do Markdown. Os botões que não cabem numa janela estreita ficam
  de fora.
- Menus nativos com atalhos e teclas de acesso, dicas na barra de ferramentas e na
  barra de estado, e uma barra de estado com posição, seleção, número de linhas, modo
  de inserção/sobreposição, zoom, indentação, codificação, fim de linha e linguagem.
  Clicar num elemento da barra de estado muda-o.
- Leitores de ecrã: a janela expõe os controlos (separadores, botões, campos, listas e
  a linha atual do editor) à UI Automation através do AccessKit.

## Atalhos de teclado

Estes são os de origem; o `shortcuts.txt` muda-os.

| Ação | Atalho |
| --- | --- |
| Novo / Abrir / Guardar / Guardar como | Ctrl+N / Ctrl+O / Ctrl+S / Ctrl+Shift+S |
| Guardar tudo | Ctrl+Alt+S |
| Imprimir (Windows) | Ctrl+P |
| Fechar separador | Ctrl+W, Ctrl+F4 |
| Reabrir separador fechado | Ctrl+Shift+T |
| Separador seguinte / anterior | Ctrl+Tab / Ctrl+Shift+Tab, Ctrl+PgDn / Ctrl+PgUp |
| Anular / Refazer | Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z |
| Cortar / Copiar / Colar | Ctrl+X / Ctrl+C / Ctrl+V (Shift+Del, Ctrl+Ins, Shift+Ins) |
| Selecionar tudo | Ctrl+A |
| Duplicar linha ou seleção | Ctrl+D |
| Apagar linha | Ctrl+Shift+K |
| Mover linha para cima / baixo | Alt+Up / Alt+Down (Ctrl+Shift+Up / Down) |
| Juntar linhas | Ctrl+J |
| Aumentar / diminuir indentação | Tab / Shift+Tab, Ctrl+] / Ctrl+[ |
| Alternar comentário | Ctrl+/ |
| Cursor acima / abaixo | Ctrl+Alt+Up / Ctrl+Alt+Down |
| Acrescentar ocorrência seguinte / selecionar todas | Ctrl+Alt+D / Ctrl+Shift+L |
| Dividir a seleção em linhas | Alt+Shift+I |
| Seleção em coluna | Alt+arrastar |
| Acrescentar cursor | Ctrl+clique |
| Inserir data/hora | F5 |
| Inserir excerto | Ctrl+Shift+J |
| Modo de sobreposição | Insert |
| Procurar / Substituir | Ctrl+F / Ctrl+H |
| Procurar seguinte / anterior | F3 / Shift+F3 (Enter / Shift+Enter na caixa de procura) |
| Opções de procura (na barra) | Alt+C maiúsculas, Alt+W palavra, Alt+R regex, Alt+L na seleção, Alt+M só as linhas que coincidem |
| Substituir tudo (na barra) | Alt+A, Ctrl+Alt+Enter |
| Procurar / substituir em ficheiros | Ctrl+Shift+F / Ctrl+Shift+H |
| Completar palavra | Ctrl+Espaço |
| Mover separador para a esquerda / direita | Ctrl+Shift+PgUp / Ctrl+Shift+PgDn |
| Ir para linha / parêntese / símbolo | Ctrl+G / Ctrl+B / Ctrl+Shift+O |
| Alternar / seguinte / anterior marcador | Ctrl+F2 / F2 / Shift+F2, Ctrl+clique no número da linha |
| Translineação | Alt+Z |
| Dobrar / desdobrar atual | Ctrl+Shift+[ / Ctrl+Shift+] |
| Dobrar tudo / desdobrar tudo | Alt+0 / Alt+Shift+0 |
| Aumentar / reduzir / repor zoom | Ctrl+= / Ctrl+- / Ctrl+0, Ctrl+roda |
| Pré-visualização de Markdown | Ctrl+Shift+M |
| Duas vistas lado a lado / passar para a outra vista | Ctrl+\ / F6 |
| Gravar / reproduzir macro | Ctrl+Shift+R / F8 |
| Ecrã inteiro | F11 |
| Paleta de comandos | Ctrl+Shift+P |
| MAIÚSCULAS / minúsculas | Ctrl+Shift+U / Ctrl+U |
| Lista de atalhos de teclado | F1 |

## Arquitetura

| Módulo | Conteúdo |
| --- | --- |
| `doc` | Buffer rope (`ropey`), seleção múltipla, anular/refazer transacional, operações de edição |
| `io` | Deteção, descodificação e codificação estrita; leitura de ficheiros e gravação atómica |
| `syntax` | Dobragem e estrutura (as definições de linguagens e o lexer incremental por linha estão no `rt-syntax`) |
| `search` | Planeamento de procura/substituição; procurar e substituir em ficheiros |
| `tools` | Transformações de texto, formatador de JSON e verificador/formatador de XML |
| `app` | Estado da aplicação, comandos, documentos, sessão, recuperação, definições, input |
| `ui` | Widgets, vista do editor, pré-visualização de Markdown (o desenho no CPU com os tipos de letra do sistema está no `rt-gfx`) |
| `i18n` | Idiomas da interface: a tabela de traduções (`strings.txt`), procura com alternativas |
| `win` | Integração Win32 do `rt-sys`: menus (com modo escuro), diálogos comuns, Clipboard, ícone na área de notificação, passagem para a instância única |
| `linux` | Integração Linux do `rt-sys`: Clipboard, diálogos com zenity ou kdialog, tipos de letra, ícone na área de notificação, passagem para a instância única |

A lógica da aplicação fala com o sistema através de um pequeno trait `Host` (diálogos e
Clipboard). Isto permite que os testes de fluxo conduzam a aplicação inteira sem janela.
O `unsafe` limita-se a chamadas Win32: o crate `rt-sys` e chamadas isoladas a `ReplaceFileW`
(gravação atómica), `GetACP` (página de código do sistema) e posição do cursor. Cada uma tem um comentário `SAFETY`.

As traduções estão em `src/i18n/strings.txt`: uma linha por texto, com o texto em inglês
dos EUA como chave e uma coluna por idioma, separadas por tabulações. Os textos dos menus
levam a sua própria tecla de acesso `&`; o japonês e o chinês usam a convenção do Windows
`ファイル(&F)`. As células en-GB ou pt-PT vazias usam en-US ou pt-BR.

Os menus escuros usam as mesmas técnicas não documentadas de outros editores Win32: as
funções de modo preferido da aplicação do uxtheme para os menus pendentes, e as mensagens
`WM_UAHDRAWMENU`/`WM_UAHDRAWMENUITEM` para desenhar a barra de menus
(`crates/rt-sys/src/win/darkmode.rs`). As funções são procuradas durante a execução, por isso, nas
versões do Windows que não as têm, os menus ficam simplesmente claros.

## Testes

`cargo test -p rpad` corre 161 testes em Windows e 159 em Linux. Cobrem o buffer e as operações de edição, as
codificações (ida e volta, deteção, caracteres não representáveis), os fins de linha, a
dobragem, a procura, as ferramentas de texto, XML, definições, ficheiros de sessão e de
recuperação e fluxos completos através de um host simulado (o lexer, o layout e os menus
são testados nos crates partilhados):

- ida e volta exata ao byte para UTF-8, UTF-8 com BOM, UTF-16 LE/BE, CR/LF/CRLF e
  Windows-1252;
- recusa de guardar caracteres não representáveis, deixando o ficheiro intacto;
- perguntas ao fechar (Cancelar / Guardar com diálogo cancelado / Guardar / Não guardar)
  e fecho do último separador;
- deteção de alterações e remoções externas, e confirmação antes de sobrepor um ficheiro
  mais recente;
- recarga automática, acompanhamento de um log, argumentos `ficheiro:linha`, indentação por
  documento e `.editorconfig`, marcadores, linhas alteradas, só as linhas que coincidem,
  separadores fixados e movidos, completar palavras, substituir em ficheiros, macros, atalhos
  alterados, duas vistas, JSON, e
  parênteses e aspas que se fecham sozinhos;
- substituir tudo com pré-visualização e uma só anulação, grupos de regex, regex inválida;
- ida e volta da recuperação após falha, recuperação desligada, restauro da sessão e
  histórico local;
- ferramentas de texto e respetiva anulação, operações de linhas, escrita com vários
  cursores, Clipboard e paleta de comandos;
- abertura de um ficheiro com mais de 16 MB em modo de ficheiro grande;
- traduções: todas as linhas têm todos os idiomas, os marcadores `{}`, as quebras de
  linha e exatamente uma tecla de acesso nos menus; dentro de cada menu (incluindo os
  menus de contexto do editor e dos separadores) as teclas de acesso não se repetem em
  nenhuma língua; todos os textos que o código traduz
  (`tr`, `tf`, avisos, nomes de ferramentas, comandos, menus e paleta) têm linha; e a
  janela inteira é desenhada em alemão com todos os painéis abertos, registando qualquer
  procura sem tradução.

## Verificado à mão (Windows 10, escala 100%)

Versão de distribuição: sem avisos, clippy limpo, todos os testes a passar. O
`dumpbin /dependents` mostra apenas DLL do sistema (sem runtime VC).

Na aplicação a correr:
- separadores, realce de Rust e Markdown, marcas de dobragem, barra de estado;
- a barra de procura e substituição com contagem em tempo real e marcas na barra de
  deslocamento;
- Alt+A → diálogo de pré-visualização de Substituir tudo → substituído e marcado como
  alterado;
- a paleta de comandos, a pré-visualização de Markdown, o painel de estrutura, a barra de
  ferramentas, os temas claro e escuro;
- a recuperação depois de o processo ter sido terminado à força (edições não guardadas
  restauradas);
- a passagem para a instância única;
- um registo de 106 MB / 1 000 001 linhas a abrir em cerca de 0,5 s com cerca de 145 MB de
  RAM, com Ctrl+End e Ir para linha instantâneos e uma contagem em segundo plano de
  1 000 000 de resultados;
- mudança de idioma durante a execução (alemão) e arranque em japonês: barra de menus,
  menus, barra de procura, barra de estado, separadores e avisos traduzidos, e texto CJK
  desenhado na janela e nos menus;
- barra de menus escura e menus Ficheiro/Editar/Formatar, menu de contexto e menu da área
  de notificação escuros no tema escuro;
- `--tray`: arranca escondido (cerca de 20 MB), um segundo arranque mostra a janela,
  Alt+F4 esconde-a mantendo as edições não guardadas, arrancar com um ficheiro mostra-a e
  abre o ficheiro, e menu do ícone › Sair termina (saída rápida com recuperação).

Não exercitado à mão (o código existe; parte tem testes unitários): composição com um
método de introdução asiático real, utilização com leitores de ecrã, os idiomas além do
alemão e do japonês no ecrã (partilham o mesmo código e as verificações da tabela),
reiniciar o Explorador em modo residente (o ícone volta a ser acrescentado com
`TaskbarCreated`), monitores de alta densidade e mudanças de DPI, arrastar a partir do
Explorador, procura em ficheiros na interface (o motor de procura tem testes unitários),
diálogos de excertos e de histórico local na interface, e tipos de letra além do
predefinido.

## Limitações

- Só Windows e Linux: ver [Linux](#linux) para o que muda aí.
- Os ficheiros acima de 256 MB são recusados. Os ficheiros acima de 16 MB abrem em modo de
  ficheiro grande: sem realce de sintaxe, dobragem, estrutura nem translineação.
- O texto é desenhado numa grelha de células monoespaçadas, sem modelação de texto
  complexo: as escritas da direita para a esquerda (árabe, hebraico) e as que precisam de
  modelação (devanágari, tailandês) aparecem como glifos separados pela ordem lógica, os
  emoji são monocromáticos e não há ligaduras.
- O realce usa um lexer por linha para cada linguagem, não um parser completo, por isso
  algumas construções raras podem ficar com a cor errada. A dobragem baseia-se em
  parênteses, etiquetas, indentação ou títulos.
- O realce de resultados no editor tem um limite para contagens muito grandes; a contagem
  em si é exata.
- As expressões regulares funcionam no texto do documento, mas não suportam look-around nem
  referências para trás (uma limitação do motor de tempo linear).
- O histórico de anulação não se mantém entre arranques, embora o texto não guardado se
  mantenha.
- Sem verificação ortográfica nem plugins. As macros não gravam o rato e a divisão em duas vistas
  não se mantém entre arranques.
- As perguntas e os diálogos Abrir, Guardar, Pasta, Tipo de letra e Imprimir são desenhados
  pelo rpad, no seu tema e idioma. Os do Windows só se usam com a janela escondida (sair pela
  área de notificação com documentos por guardar e a recuperação desligada). O diálogo de
  impressão não tem as definições da impressora (papel, orientação, qualidade): vêm das
  predefinições da impressora no Windows.
- Os nomes das teclas dos atalhos (Ctrl, Shift…) aparecem em inglês nos menus, em todos os
  idiomas. A ajuda da linha de comandos (`--help`) está em inglês.
- As traduções foram escritas para este projeto; as correções de falantes nativos são
  bem-vindas em `src/i18n/strings.txt`.

## Licença

MIT. Ver [LICENSE](../../LICENSE).
