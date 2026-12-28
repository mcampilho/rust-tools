# rlaunch

Um menu portátil de aplicações para Windows e Linux, escrito em Rust. Junta os
programas instalados com o Scoop, os do menu Iniciar e os das tuas pastas num
só menu, por categorias, com uma caixa de procura.

[English version](README.md)

O rlaunch faz parte do [rust-tools](../../README.pt.md). Os comandos abaixo
correm na raiz do repositório. **Está a ser feito por fases**: ver [Fases](#fases).

O `rlaunch.exe` é um único executável com cerca de 2,2 MB: sem instalador nem
runtime. Não faz ligações à rede (salvo **Procurar atualizações**, quando o
escolhes) e não tem telemetria.

## Utilização

```text
rlaunch [--tray]
```

O rlaunch fica na área de notificação. O menu abre pelo ícone, pelo atalho de
teclado (**Ctrl+Alt+Espaço**) ou arrancando o rlaunch outra vez, junto à área de
notificação do ecrã onde está o ponteiro, e fecha quando outra coisa recebe o foco. `--tray`
arranca sem abrir o menu.

- **À esquerda:** as categorias; um clique (ou Enter) abre uma, a seta no topo
  volta atrás. Uma categoria pode ter subgrupos, que aparecem primeiro (ver
  [Categorias](#categorias)).
- **Procura:** é só escrever. Os acentos não contam. Cima, Baixo e Enter
  escolhem; Esc limpa, volta atrás e depois fecha. Com o Everything a correr,
  encontra também ficheiros (ver [Ficheiros](#ficheiros)).
- **À direita:** as pastas Documentos, Transferências, Imagens, Música e Vídeos,
  **Explorar**, Opções, Acerca de e Sair.
- **Em baixo:** o espaço livre do disco.
- Os **favoritos** ficam no topo, acima das categorias.
- **Afixar** (ao lado da procura): o menu fica aberto quando outra coisa recebe
  o foco, para se poder arrastar ficheiros para ele.

### Ficheiros

Em Windows, quando o [Everything](https://www.voidtools.com) está a correr (a
janela ou o ícone na área de notificação; só ao serviço não se pode perguntar), o
que escreves encontra também ficheiros e pastas, abaixo dos programas, a partir
de duas letras. Aparecem até 20, no máximo três com o mesmo nome: primeiro os
nomes que melhor correspondem, depois os alterados há menos tempo. Os ficheiros
do Windows, dos programas instalados e das ferramentas de desenvolvimento só
aparecem quando há pouco mais. A linha por baixo da lista diz onde está o
selecionado; Enter ou um clique abre-o, e o botão direito tem **Abrir localização
do ficheiro**.

**Ver todos no Everything** leva a procura para a janela do Everything. A sintaxe
dele também funciona aqui (`ext:pdf fatura`). Sem o Everything, a procura encontra
só programas, como antes; **Opções > Ficheiros do Everything na procura** desliga
os ficheiros.

### Os teus programas

Botão direito num programa (ou a tecla Menu, ou Shift+F10): **Abrir**,
**Executar como administrador** (também Ctrl+Shift+Enter; Windows), **Executar sempre como administrador** (o programa
fica com um escudo), **Abrir
localização do ficheiro**, **Adicionar aos favoritos**, **Mudar o nome** (um nome
vazio repõe o original), **Categoria**, **Mudar o ícone…** (`.ico`, `.png`, um
programa ou um atalho) e **Ocultar**. Os ocultos estão em **Opções > Ocultos**,
onde o mesmo menu os volta a mostrar.

**Opções > Adicionar programa…** acrescenta qualquer ficheiro, um programa
ou um documento; arrastá-lo para o menu afixado faz o mesmo (uma pasta arrastada
junta-se às tuas pastas). O menu dele tem **Remover do menu**. Os atalhos e os
programas nunca são alterados: o que escolhes fica nas definições do rlaunch.

**Modo admin**, na coluna da direita (ou **Reiniciar como administrador** no
menu do ícone), arranca o rlaunch outra vez com direitos de administrador; para
voltar ao normal, **Sair** e arrancar de novo.

Quando o próprio rlaunch corre como administrador, um escudo toma o lugar do
logótipo e uma linha avisa: o que ele abrir também fica com esses direitos.

### Opções

Separador **Programas**:

- **Programas de:** os atalhos que o Scoop cria no menu Iniciar (`Scoop Apps`),
  o resto do menu Iniciar e **As minhas pastas**: qualquer pasta de programas ou
  atalhos, seguida até três níveis (ver [PortableApps](#portableapps)).
- **Iniciar com o Windows** e **Arrancar sempre como administrador** (Windows):
  o Windows pede confirmação em cada arranque, também quando o rlaunch inicia
  com a sessão; se recusares, arranca sem esses direitos.
- **Atalho de teclado:** Ctrl+Alt+Espaço, Ctrl+Shift+Espaço, Alt+Shift+Espaço,
  Win+Shift+Espaço ou desativado. Quando outro programa já tem a combinação, o
  menu avisa: escolhe outra.
- Língua.

Separador **Aspeto**:

- **Tema** (claro, escuro ou como o sistema) e **Cor** da moldura: sete cores ou
  uma feita a partir da cor de realce do sistema.
- **Tamanho:** 100% (350×480), 115% ou 130%. **Linhas:** compactas, ou grandes
  com ícones maiores.
- **Transparência** (Windows): desativada, ou de 10% a 40%.
- **Posição** (em Linux só em X11, e sem "junto ao ponteiro"): à direita (junto ao relógio), à esquerda, ao centro ou
  junto ao ponteiro.

Para cores à tua medida, põe um ficheiro `theme.ini` ao lado do `settings.ini`.
É lido sempre que o menu abre; cada linha substitui uma cor, e as que faltam
ficam como estão:

```ini
frame=#202040
accent=#FF8800
list=#FFFFFF
text=#101010
```

Os nomes são `frame`, `frame_text`, `frame_dim`, `frame_hover`, `list`, `text`,
`dim`, `border`, `hover`, `accent`, `on_accent` e `warn`.

Os desinstaladores, manuais e atalhos para páginas ficam de fora, e um programa
com o mesmo nome em dois sítios aparece uma vez (primeiro o do Scoop). Onde há
`x.exe`, `x64.exe` e `x64a.exe` na mesma pasta (como nas Sysinternals), só é
listado o que serve o computador: `x64.exe` num PC de 64 bits, `x64a.exe` num
ARM.

**Programas de consola** (Windows): um `.exe` sem janela própria abre numa
consola que fica aberta, na pasta dele, para se ler o resultado e voltar a
corrê-lo com argumentos. Botão direito > **Manter a consola aberta** liga ou
desliga isto por programa (também em `.bat` e `.cmd`; os atalhos abrem como o
Windows os abre).

**Executar com argumentos…** (Windows; botão direito num `.exe`, `.bat`, `.cmd`
ou atalho): escreve os argumentos na linha do programa e carrega em Enter. Os
últimos oito ficam guardados por programa: aparece o mais recente, e Cima/Baixo
percorrem os outros. Esc, ou um clique fora, desiste. Numa consola a linha é a
dela, por isso `|` e `>` funcionam.

## Categorias

Há dez categorias de origem, deduzidas do nome dos programas conhecidos (os
outros vão para **Outros**), e as tuas. Há dois níveis: categoria e subgrupo.

**Pelas tuas pastas.** Cada pasta em **Opções > As minhas pastas** tem um botão
que escolhe de onde vêm as categorias:

- **Automático** (o habitual): se há atalhos arrumados em subpastas, como
  **Subpastas**; senão, **Pelo nome**.
- **Subpastas:** a subpasta é a categoria e a pasta dentro dela o subgrupo
  (`links\Office\LibreOffice`). O que está solto na raiz é deduzido pelo nome.
- **Uma categoria:** a própria pasta é a categoria (por exemplo `SysInternals`),
  e as subpastas os subgrupos.
- **Pelo nome:** as pastas não contam.

Um programa que também esteja no Scoop fica na categoria que a tua pasta lhe dá.

**Pelo menu Iniciar.** Uma subpasta dele com quatro ou mais programas (`Administrative
Tools`, `Chrome Apps`) é um subgrupo, na categoria da maioria deles.

**Arrastar.** Uma categoria tua para o meio de outra passa a subcategoria dela
(os subgrupos que tivesse juntam-se num só, até voltar a sair); um subgrupo
arrastado para a seta de voltar passa a categoria. Um programa arrastado para
uma categoria muda para lá.

**Vários de uma vez.** Ctrl+clique marca e desmarca, Shift+clique ou
Shift+setas marca um intervalo, Ctrl+A marca todos os da lista (também numa
procura). Depois arrasta-os, ou botão direito > **Mover N programas para**,
**Adicionar aos favoritos** ou **Ocultar**. Esc desmarca.

**Ordem.** **Opções > Aspeto > Ordem**: **Alfabética** (Outros no fim) ou **A
minha ordem**, em que se arrastam as categorias para entre as outras (a borda de
cima ou de baixo de uma linha; o meio continua a meter dentro) ou se usa
**Mover para cima/baixo** no menu do botão direito.

**À mão.** Botão direito num programa > **Categoria** escolhe outra, ou **Nova
categoria…** (escreve `Nome` ou `Nome/Subgrupo`). Botão direito numa categoria
tua ou num subgrupo: **Mudar o nome** ou **Remover categoria** (os programas de
um subgrupo ficam na categoria; os de uma categoria vão para **Outros**, ou
voltam à dedução se foste tu que os lá puseste). A tua escolha ganha à pasta, e
a pasta ganha à dedução. Nada muda nas pastas: fica nas definições do rlaunch.

## PortableApps

Uma pasta com aplicações no formato da [PortableApps.com](https://portableapps.com)
é lida como tal, onde quer que esteja nas tuas pastas: cada aplicação diz o seu
nome (sem "Portable"), categoria e programas, e nada mais lá dentro é listado.
Adicionar a pasta (ou a pasta que contém `PortableApps`) traz também os
favoritos e os programas com nome ou categoria mudados e ocultos do menu da
PortableApps; o que já escolheste no rlaunch mantém-se. Os ficheiros da suite só
são lidos.

As outras suites não são lidas no seu próprio formato: adiciona a pasta de
programas delas.

### Numa pen USB

Cria um ficheiro vazio chamado `rlaunch.portable` ao lado do `rlaunch.exe`: as
definições passam a ficar ali, as pastas do mesmo disco são encontradas quando a
pen muda de letra, **Explorar** abre a pen e a barra mostra o seu espaço.
Desliga o Scoop e o menu Iniciar para ver só o que está na pen. Da primeira
vez, uma pasta PortableApps ao lado da do rlaunch, ou nos sítios habituais da
pen, é encontrada e acrescentada.

Sem esse ficheiro, as definições ficam em `%APPDATA%\rlaunch`.

## Linux

O menu lê as aplicações instaladas (ficheiros `.desktop`: o nome na língua do
menu, as categorias e os ícones, PNG ou SVG, do tema de ícones do ambiente de
trabalho; as escondidas do teu ambiente ficam de fora) e as tuas pastas, onde
lista ficheiros `.desktop`, programas executáveis, scripts e AppImages. Um
programa de uma pasta arranca nessa pasta. Documentos, Transferências e as
outras seguem os nomes do `user-dirs.dirs`.

O que é diferente do Windows:

- não tem atalho de teclado próprio: associa um a `rlaunch` nas definições do
  ambiente de trabalho (arrancá-lo outra vez abre o menu);
- a **Posição** funciona em X11; em Wayland é o ambiente que coloca a janela;
- arrastar ficheiros para o menu funciona em X11, não em Wayland;
- não há transparência nem opções de administrador;
- o menu fica na área de notificação onde a houver (StatusNotifierItem; no GNOME,
  com uma extensão). Sem ela, fechar o menu termina o programa.

## Fases

1. **Feito:** o menu na área de notificação com o atalho de teclado, Scoop, menu
   Iniciar e pastas próprias, categorias, procura, abrir programas.
2. **Feito:** favoritos, ocultar, mudar o nome, a categoria e o ícone,
   acrescentar um programa solto, executar como administrador.
3. **Feito:** temas e aspeto.
4. **Feito para a PortableApps:** as aplicações e as escolhas do menu dela. As
   outras suites ainda não são lidas no seu próprio formato.
5. **Feito:** Linux completo (ícones, programas das pastas).
6. **Feito:** categorias das pastas, do menu Iniciar e do utilizador, em dois
   níveis; arrastar, ordem própria, marcar vários, consolas.

## Compilar

```powershell
./dev.ps1 build --profile release-small -p rlaunch
./dev.ps1 test -p rlaunch
```
