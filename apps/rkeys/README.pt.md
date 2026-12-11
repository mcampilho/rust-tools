# rkeys

Macros de teclas portáteis para Windows, escrito em Rust. Cada programa tem
as suas macros: uma tecla especial escreve uma sequência de texto e teclas no
programa que está à frente, como o F10 no rpad a escrever
`CTRL+H amanha TAB amanhã ENTER`.

[English version](README.md)

O rkeys faz parte do [rust-tools](../../README.pt.md). Os comandos abaixo
correm a partir da raiz do repositório.

O `rkeys.exe` é um único executável de 1,9 MB: sem instalador, sem runtime,
sem DLLs além das que vêm com o Windows. Não faz ligações à rede nem tem
telemetria (só **Ajuda › Procurar atualizações…**, quando o escolhe). Só
funciona em Windows.

## Utilização

```text
rkeys [--tray] [--new-window] [--admin]
```

1. **Ficheiro › Acrescentar programa…** (Ctrl+O) lista os programas a correr;
   escolha um. Um programa é reconhecido pelo caminho, e pelo nome quando foi
   mudado de sítio.
2. **Ficheiro › Nova macro** (Ctrl+N) junta uma macro ao programa
   selecionado. Escolha a tecla e quando funciona:
   - **Maximizada ou não**: seja qual for o estado da janela;
   - **Só maximizada**: só com a janela do programa maximizada;
   - **Só não maximizada**: só com ela não maximizada.

   Uma janela minimizada nunca recebe macros.
3. Escreva a sequência (Enter ou F2 edita, Esc termina).

Enquanto o rkeys corre (com a janela ou residente), carregar na tecla nesse
programa escreve a sequência. Nos outros programas a tecla faz o que sempre
fez. **Ficheiro › Pausar macros** (Ctrl+P) desliga todas as macros por algum
tempo.

### As teclas

F1–F12, Print Screen, Scroll Lock, Pause, Insert, Home, Page Up, Delete, End,
Page Down, Backspace, Tab, Caps Lock, Enter, Num Lock, Esc e os
modificadores: Shift esquerdo e direito, Ctrl esquerdo e direito, Windows,
Alt esquerdo e Alt Gr.

- Uma tecla normal com macro no programa da frente é engolida: o programa não
  a vê. Mantida carregada, a macro volta a ser escrita a cada repetição.
- Um modificador dispara quando é **tocado sozinho**: carregado e largado em
  menos de um segundo, sem outra tecla nem clique do rato pelo meio. Ctrl+C,
  Shift+clique e Alt+Tab funcionam como sempre. Depois de um Alt, Alt Gr ou
  Windows tocado, o rkeys envia uma tecla inofensiva, para não abrir a barra
  de menus nem o menu Iniciar.
- A tecla **Fn** dos portáteis é tratada pelo próprio teclado e nunca chega
  ao Windows, por isso nenhum programa a pode usar.

### Sequências

```text
CTRL+H amanha TAB amanhã ENTER
```

- Os nomes de teclas em maiúsculas são teclas: `ENTER`, `TAB`, `ESC`,
  `SPACE`, `BACKSPACE`, `DELETE`, `INSERT`, `HOME`, `END`, `PGUP`, `PGDN`,
  `UP`, `DOWN`, `LEFT`, `RIGHT`, `F1`–`F24`, `CAPSLOCK`, `NUMLOCK`,
  `SCROLLLOCK`, `PRTSCN`, `PAUSE`, `MENU`.
- As combinações juntam teclas com `+`: `CTRL+H`, `CTRL+SHIFT+S`, `ALT+F4`,
  `WIN+D` (os modificadores e a tecla a seguir em maiúsculas ou minúsculas).
- Tudo o resto é texto, escrito como está, seja qual for o layout do teclado:
  palavras seguidas mantêm os espaços entre elas. Os caracteres que têm uma
  tecla no teclado são escritos com essa tecla (e o Shift), como uma pessoa
  faria, porque muitos programas e jogos só leem teclas; os outros (os do Alt
  Gr, os acentos de tecla morta, outros alfabetos) vão como caracteres
  Unicode.
- O texto entre aspas é exato: `"TAB"` escreve a palavra, `" olá "` mantém os
  espaços; `\"` e `\\` entre aspas são uma aspa e uma barra invertida.
- `WAIT 300` espera 300 ms (até 60000).
- `<frases 1>` escreve a linha seguinte da lista `frases 1`: de cada vez que
  se carrega na tecla, a linha a seguir à última (de volta à primeira depois
  do fim). `<?frases 1>` escreve uma linha ao acaso, nunca a mesma duas vezes
  seguidas. Exemplo: `CTRL+F <frases 1> ENTER`.

### Listas

Uma lista é um ficheiro de texto com um item (uma palavra ou uma frase) por
linha, com o nome da lista (`frases 1.txt`), na pasta `lists` ao lado das
macros; **Ficheiro › Abrir a pasta das listas** abre-a. As linhas em branco
ficam de fora. A mesma lista serve para todos os programas. O ficheiro é lido
cada vez que uma macro começa, por isso uma alteração conta logo. A posição de
cada lista fica em `lists.txt`, e a linha seguinte continua mesmo depois de o
rkeys arrancar de novo. Uma macro que use uma lista que não existe ou está
vazia não escreve nada e diz isso na barra de estado; o editor também avisa.

**Ajuda › Como escrever sequências** (F1) mostra isto na janela.
**Ver › Passos mais lentos** e **Passos mais rápidos** mudam a pausa entre
passos (20 ms por omissão). Se outra janela vier para a frente enquanto uma
macro está a ser escrita, o rkeys pára.

**Administrador:** o Windows não deixa um programa enviar teclas a outro que
corre como administrador. Esses programas aparecem bloqueados; **Ficheiro ›
Reiniciar como administrador** (ou `rkeys --admin`) abre o rkeys de novo
elevado, com as macros e as definições do utilizador do ambiente de trabalho.

**Modo residente:** `rkeys --tray` arranca escondido na área de notificação,
onde as macros continuam a funcionar. Lançar o rkeys de novo ou clicar no
ícone mostra a janela; fechar a janela só a esconde. O menu do ícone pausa e
retoma as macros, e sai. **Ficheiro › Iniciar com o Windows** arranca-o assim
com a sessão.

As macros ficam em `macros.txt` e as definições em `settings.ini`, em
`%APPDATA%\rkeys`, ou ao lado do programa quando lá existe um ficheiro
chamado `rkeys.portable`.

## Teclado

| Teclas | Faz |
| --- | --- |
| Ctrl+O | Acrescentar um programa |
| Ctrl+N | Nova macro |
| Ctrl+P | Pausar as macros |
| Ctrl+Shift+Del | Eliminar a macro |
| F1 | Como escrever sequências |
| ↑ ↓ | Outra macro |
| PgUp PgDn | Outro programa |
| Enter, F2 | Editar a sequência |
| Esc | Terminar a edição |

## Compilar

```powershell
./dev.ps1 build --profile release-small -p rkeys
./dev.ps1 test -p rkeys
```

## Línguas

Inglês, inglês britânico, alemão, espanhol, francês, italiano, japonês,
português do Brasil e europeu e chinês simplificado (**Ver › Língua da
interface**).

## Licença

MIT.
