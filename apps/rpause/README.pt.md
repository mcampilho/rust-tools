# rpause

Um pausador de programas portátil para Windows e Linux, escrito em Rust. Fecha
ou suspende por algum tempo os programas que escolher, para não atrapalharem
outra coisa, e volta a iniciá-los depois, todos ou só alguns, tal como
estavam.

[English version](README.md)

O rpause faz parte do [rust-tools](../../README.pt.md). Os comandos abaixo
correm a partir da raiz do repositório.

O `rpause.exe` é um único executável de 1,9 MB: sem instalador, sem runtime,
sem DLLs além das que vêm com o Windows. Não faz ligações de rede nem tem
telemetria (só **Ajuda › Procurar atualizações…**, quando o escolhe).

## Utilização

```text
rpause [--tray] [--new-window] [--admin]
```

O rpause lista os programas a correr, uma linha por programa (as dezenas de
processos de um browser são uma só linha), agrupados por tipo: navegadores,
consolas, editores e IDE, Office e correio, chat e chamadas, multimédia e
gráficos, jogos, sincronização na nuvem e outros. Os botões por cima da lista
marcam um tipo inteiro; as caixas marcam um programa. Os programas sem janela
(ajudantes em segundo plano) aparecem com **Ver › Mostrar programas em
segundo plano**.

- **TERMINAR PROCESSOS** (Ctrl+K) pede aos programas marcados que fechem,
  como o botão de fechar faria. Cada linha fica a vermelho quando o programa
  acaba. Um programa que pergunte alguma coisa (se deve guardar) fica aberto;
  um que não acabe em 10 segundos fica na lista como *Não fechou* e, quando
  acabar, como fechado, pronto a voltar a iniciar. **Editar › Terminar já…**
  (Ctrl+Shift+K) termina-os de imediato, sem lhes perguntar.
- **SUSPENDER PROCESSOS** (Ctrl+P) para todos os processos dos programas
  marcados sem os fechar: ficam com a memória e as janelas, e não gastam
  processador.
- **REINICIAR PROCESSOS** (Ctrl+R) volta a iniciar os programas em pausa: os
  marcados, ou todos quando nenhum está marcado. Um programa fechado arranca
  com a mesma linha de comando, na mesma pasta, pelo mesmo pai quando este
  ainda corre, e com os direitos que tinha: um programa seu como o utilizador,
  nunca como administrador por o rpause o ser; um que corria como
  administrador como administrador (o rpause também tem de estar). Um suspenso
  volta a correr. Cada linha fica a verde.
- **Editar › Esquecer os fechados…** larga os programas fechados sem os
  iniciar.

Antes de fechar um programa, a forma como foi iniciado fica escrita no
`paused.txt` da pasta das definições, para poder voltar a iniciá-lo mesmo
depois de reiniciar o rpause ou o computador. Só o primeiro processo de cada
programa é iniciado de novo: um browser inicia os seus ajudantes.

Nunca aparecem: os processos do sistema, o software de segurança (antivírus,
firewall), o próprio rpause e, salvo com **Ver › Mostrar o Explorador de
Ficheiros**, o ambiente de trabalho.

**Administrador (Windows):** **Ficheiro › Reiniciar como administrador**, ou
`rpause --admin`, volta a abrir o rpause elevado (o Windows pergunta antes;
um utilizador padrão escreve a palavra-passe de um administrador, e o rpause
continua a tratar o utilizador da sessão como dono dos seus programas e a usar
as definições dele). Sem isso, a janela só lista os programas, e os que correm
como administrador aparecem como *Só como administrador* e não se podem
marcar. Como administrador também se podem pausar os programas de outros
utilizadores (nunca os do sistema, na pasta do Windows), e a janela ganha um
segundo painel, por baixo dos programas, para os serviços.

**Serviços (Windows, como administrador):** o painel de baixo lista os
serviços a correr que se podem parar: os de outras empresas e uma lista curta de serviços do Windows
que podem parar algum tempo sem mal (pesquisa, impressão, atualizações,
telemetria, Xbox, fax…). Nunca a base do Windows (RPC, rede, sessões…) nem o
software de segurança. O painel tem a sua barra de botões: **PARAR SERVIÇOS**
(Ctrl+Shift+S) para os serviços marcados (e antes os que estão a correr e
precisam deles, iniciados de novo depois deles); **REINICIAR SERVIÇOS**
(Ctrl+Shift+R) volta a iniciá-los. Os botões dos programas não lhes mexem, e o
processo de um serviço nunca é suspenso nem terminado. **Ver › Mostrar serviços** esconde o painel.

O painel de detalhes (numa janela larga) mostra o caminho do programa
selecionado, a linha de comando com que vai ser iniciado (ou o nome do
serviço) e os seus processos.

**Modo residente:** `rpause --tray` arranca escondido na área de notificação.
Lançar o rpause outra vez ou clicar no ícone mostra a janela; fechar a janela
só a esconde. Sai-se pelo menu do ícone ou por Ficheiro › Sair.
`--new-window` abre uma janela à parte mesmo com o rpause residente.
**Ficheiro › Iniciar com o Windows** (Iniciar ao entrar na sessão, em Linux)
arranca-o assim com a sessão.

As definições ficam em `%APPDATA%\rpause` (Windows) ou `~/.config/rpause`
(Linux), ou ao lado do programa quando lá existe um ficheiro `rpause.portable`.

## Teclado

| Teclas | Faz |
| --- | --- |
| F5 | Atualizar |
| Ctrl+K | Terminar processos |
| Ctrl+P | Suspender processos |
| Ctrl+R | Reiniciar processos |
| Ctrl+Shift+K | Terminar já |
| Ctrl+Shift+S | Parar serviços |
| Ctrl+Shift+R | Reiniciar serviços |
| Ctrl+A / Ctrl+Shift+A | Marcar / desmarcar tudo |
| Espaço | Marcar a linha selecionada |
| Ctrl+E | Abrir a pasta |
| Ctrl+Shift+C | Copiar os detalhes |

## Compilar

```powershell
./dev.ps1 build --profile release-small -p rpause
./dev.ps1 test -p rpause
```

## Línguas

Inglês, inglês britânico, alemão, espanhol, francês, italiano, japonês,
português do Brasil e europeu, chinês simplificado (**Ver › Língua da
interface**).

## Licença

MIT.
