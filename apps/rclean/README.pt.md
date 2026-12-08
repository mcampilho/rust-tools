# rclean

Um limpador portátil para Windows e Linux, escrito em Rust. Mostra quanto
ocupam os ficheiros temporários do sistema e as caches dos browsers, e apaga o
que marcar, depois de perguntar.

[English version](README.md)

O rclean faz parte do [rust-tools](../../README.pt.md). Os comandos abaixo
correm na raiz do repositório.

O `rclean.exe` é um único executável de 1,9 MB: sem instalador, sem runtime,
sem DLLs além das que vêm com o Windows. Não faz ligações à rede e não tem
telemetria. Limpa os ficheiros temporários, as caches dos browsers e as dos
gestores de pacotes, os atalhos inválidos e as entradas inválidas do registo
(ver [Fases](#fases)).

## Utilização

```text
rclean
```

Ao arrancar, o rclean vê logo o que cada item tem (**Analisar**, F5, volta a
fazê-lo) e mostra, em cada um, quantos ficheiros e quanto espaço; o título de
cada grupo (Windows ou Linux, e depois cada browser encontrado) soma os seus
itens. Marque o que quer ver sair (um clique na caixa, Espaço na linha
selecionada, a caixa do grupo para o grupo inteiro) e carregue em **Limpar**
(Ctrl+L): o rclean diz o que vai apagar e quanto, e pergunta antes de começar.
Depois volta a analisar. **Parar** (Esc) para depois do item em curso.

As marcas ficam guardadas. **Marcar os habituais** volta às que vêm marcadas à
partida; as outras (miniaturas, caches de shaders, a Reciclagem) ficam à sua
escolha.

**Modo residente:** `rclean --tray` arranca escondido na área de notificação, sem
analisar nada até ser mostrado. Voltar a arrancar o rclean ou clicar no ícone mostra
a janela e analisa outra vez; fechar a janela só a esconde, e uma limpeza continua.
Para sair, use o menu do ícone ou Ficheiro › Sair. `--new-window` abre uma janela à
parte mesmo com o rclean residente. **Ficheiro › Integração com o Windows › Iniciar com o Windows** (Iniciar ao
entrar na sessão, em Linux) arranca-o assim com a sessão, só para o utilizador atual
(a chave Run, ou `~/.config/autostart/rclean.desktop`); escolhê-lo outra vez
desliga-o.

### O que é limpo

| Item | Onde | Marcado à partida |
| --- | --- | --- |
| Ficheiros temporários | `%TEMP%`: ficheiros sem alterações há um dia | sim |
| Ficheiros temporários do Windows | `C:\Windows\Temp`: ficheiros sem alterações há um dia (administrador) | sim |
| Transferências do Windows Update | `C:\Windows\SoftwareDistribution\Download` (administrador) | sim |
| Relatórios de erros | `%LOCALAPPDATA%\Microsoft\Windows\WER`, `%LOCALAPPDATA%\CrashDumps` | sim |
| Relatórios de erros do sistema | `C:\ProgramData\Microsoft\Windows\WER\ReportArchive` e `ReportQueue` (administrador) | sim |
| Despejos de memória | `C:\Windows\Minidump`, `C:\Windows\MEMORY.DMP` (administrador) | sim |
| Cache de miniaturas | `thumbcache_*` em `%LOCALAPPDATA%\Microsoft\Windows\Explorer` | não |
| Caches de shaders gráficos | DirectX (`D3DSCache`), NVIDIA e AMD | não |
| Reciclagem | a de todas as unidades, através do Windows | não |
| Cache de um browser | `Cache`, `Code Cache`, `GPUCache` e caches do Service Worker de cada perfil, e as caches de shaders: Chrome, Edge, Brave, Vivaldi, Opera, Chromium; `cache2` e `startupCache` do Firefox, também LibreWolf, Waterfox e Floorp | sim |

Só o que existe para deitar fora: o histórico, os cookies, as palavras-passe,
as sessões e as definições dos browsers nunca são tocados. Um browser aparece
quando tem cache.

### Ferramentas de IA (Claude, Codex)

Um grupo para o Claude (a aplicação de ambiente de trabalho e o Claude Code) e outro para o Codex, quando existem:

| O quê | Onde | Marcado |
|---|---|---|
| Cache | `Cache`, `Code Cache`, `GPUCache`, `Dawn*Cache` e caches de shaders do browser embutido (Claude: `%APPDATA%\Claude`; Codex: `%APPDATA%\Codex\web\Codex`) | sim |
| Registos | `%LOCALAPPDATA%\Claude\logs`, `%LOCALAPPDATA%\Codex\Logs` | sim |
| Ficheiros temporários | `%TEMP%\claude` (só o que tem um dia: as sessões abertas guardam aí as suas pastas de trabalho) e `%LOCALAPPDATA%\claude-cli-nodejs\Cache` | sim |

Nunca o trabalho: sessões e históricos (`~\.claude\projects`, `file-history`, `todos`, `~\.codex\sessions`),
`claude-code`, `claude-code-sessions`, `local-agent-mode-sessions`, `uv-runtime`, `Claude Extensions`, nem os dados do
browser (`IndexedDB`, `Local Storage`, `Partitions`, cookies). Em Linux o mesmo em `~/.config/Claude` (não
verificado num sistema real).

### Gestores de pacotes

Cada gestor de pacotes encontrado (no `PATH`, ou pela sua pasta) tem um grupo
próprio. A cache é medida pelas pastas e limpa pelo comando do próprio gestor,
para ele manter os seus registos certos; o Cargo e o vcpkg não têm esse
comando e perdem as pastas.

| Gestor | Item | Limpo com | Marcado à partida |
| --- | --- | --- | --- |
| Scoop | Transferências (`<scoop>\cache`) | `scoop cache rm *` | sim |
| Scoop | Versões antigas (as que ficam depois de atualizar) | `scoop cleanup *` | não |
| Chocolatey | Cache | `choco cache remove` (administrador) | sim |
| pip | Cache | `python -m pip cache purge` | sim |
| npm | Cache (onde o `npm config get cache` diz) | `npm cache clean --force` | sim |
| Yarn | Cache | `yarn cache clean` | sim |
| pnpm | Repositório: pacotes que nenhum projeto usa | `pnpm store prune` | não |
| Go | Cache de compilação | `go clean -cache` | sim |
| NuGet | Cache HTTP (os pacotes que os projetos usam ficam) | `dotnet nuget locals http-cache --clear` | sim |
| Cargo | `registry/cache`, `registry/src`, `git/checkouts` | apagados | sim |
| vcpkg | `downloads`, `buildtrees`, `packages` | apagados | sim |

Em Linux também o apt (`apt-get clean`), o dnf (`dnf clean all`), o zypper e o
pacman, através do `pkexec` (pede a palavra-passe); os runtimes do Flatpak que
já nada usa (`flatpak uninstall --unused`, tamanho só conhecido depois) e as
revisões antigas do Snap (`snap remove <nome> --revision=<n>`), ambos
desmarcados à partida. Quando um comando não funciona, o resumo final diz o
que ele escreveu.

### Atalhos inválidos

Atalhos que abrem algo que já não existe, por sítio: o menu Iniciar (o seu, e o
de todos com direitos de administrador), o ambiente de trabalho (o seu, e o de
todos), a barra de tarefas e a Iniciação rápida, Enviar para, e os itens
recentes. Em Linux, as suas entradas do menu (ficheiros `.desktop` em
`~/.local/share/applications`), o ambiente de trabalho, o arranque automático
e as ligações para nada em `~/.local/bin`. Os detalhes mostram cada um e o que
abria.

Um atalho para a rede, ou para um disco que não está ligado agora (um disco
USB desligado), não conta como inválido: ninguém pode saber. Os atalhos
inválidos vão para a Reciclagem (o lixo em Linux), para poderem ser repostos.

### Entradas inválidas do registo (Windows)

Entradas que nomeiam um ficheiro ou uma pasta que já não existe:

| Item | Onde | Administrador |
| --- | --- | --- |
| Entradas de desinstalação | entradas `Uninstall` cujo desinstalador e pasta já não existem (não as do Windows Installer) | as suas: não; as do sistema: sim |
| Entradas de arranque | valores `Run` e `RunOnce` cujo programa já não existe | as suas: não; as do sistema: sim |
| Caminhos de programas | `App Paths` cujo programa já não existe | sim |
| Nomes de programas | `MuiCache`: nomes que o Explorador guardou de programas que já não existem | não |
| Abrir com | `Classes\Applications` cujos programas já não existem todos | não |
| Ficheiros partilhados | contagens `SharedDLLs` de ficheiros que já não existem | sim |
| Pastas do instalador | a lista de pastas do Windows Installer, as que já não existem | sim |
| Tipos de letra | tipos de letra cujo ficheiro já não existe | sim |
| Ficheiros de ajuda | ficheiros de ajuda registados (`Help`, `HTML Help`) cujo ficheiro já não existe | sim |
| Sons | sons de eventos do Windows cujo ficheiro já não existe (o evento fica, sem som) | não |
| Regras da firewall | regras da Firewall do Windows de programas que já não existem | sim |

Só se verificam caminhos completos num disco que está lá: nunca nomes sem
caminho (`rundll32.exe`), a rede, nem um disco desligado; o `System32` de uma
entrada de 32 bits procura-se também no `SysWOW64`. Cada entrada é guardada
primeiro num ficheiro `.reg`, em `backups\registry <data>` ao lado das
definições (um ficheiro por item); o fim da limpeza diz onde. Um duplo clique
no ficheiro repõe as suas entradas. Os detalhes mostram cada entrada e o que
nomeava.

Os itens marcados "administrador" precisam de direitos de administrador: sem
eles aparecem a cinzento, com **Reiniciar como administrador** por cima da
lista.

### O serviço opcional

Com o serviço [rtsvc](../rtsvc/README.pt.md) instalado (Windows, uma vez, numa linha de comandos elevada), os
itens marcados "administrador" mostram quantos ficheiros e quanto espaço têm mesmo que o rclean não tenha sido
aberto como administrador (a barra de estado diz "tamanhos do que precisa de direitos: do serviço"). Continuam a
precisar de direitos de administrador para serem limpos.

### Como apaga

- Os temporários e as caches são apagados de vez, não vão para a Reciclagem:
  são feitos para deitar fora, e só a encheriam.
- Pastas temporárias: só os ficheiros sem alterações há um dia, para nada que
  um programa aberto esteja a usar sair.
- Um ficheiro em uso não se pode apagar: fica, e é contado ("em uso ficaram").
  Quando um browser está aberto, a linha dele di-lo; feche-o primeiro para o
  limpar todo.
- Ligações e junções lá dentro não são seguidas nem apagadas. As próprias
  pastas ficam (sai só o que têm); as pastas lá dentro que ficam vazias são
  removidas.
- Os ficheiros só de leitura também são apagados.

**Colunas:** arraste a linha entre os títulos de duas colunas para alargar ou estreitar uma coluna; as outras colunas mexem-se para dar lugar; com Shift carregado, só mudam as duas colunas encostadas à linha e as outras ficam onde estão. Um duplo clique na linha põe-na de volta na sua largura. As larguras ficam guardadas nas definições.

## Teclado

| Tecla | Ação |
| --- | --- |
| F5 | Analisar de novo |
| Ctrl+L | Limpar o que está marcado |
| Esc | Parar |
| ↑ ↓ PgUp PgDn Home End | Mover na lista |
| Espaço | Marcar ou desmarcar a linha selecionada |
| Ctrl+A | Marcar tudo |
| Ctrl+E | Abrir a pasta no Explorador |
| Ctrl+Shift+C | Copiar os detalhes |
| F1 | Atalhos de teclado |

## Definições

O tema, a língua, o tamanho da janela e as marcas ficam em `settings.ini`, em
`%APPDATA%\rclean` (Windows) ou `~/.config/rclean` (Linux), ou ao lado do
programa quando lá existe um ficheiro `rclean.portable`.

## Compilar

```powershell
./dev.ps1 build --profile release-small -p rclean
./dev.ps1 test -p rclean
```

O resultado é `target\release-small\rclean.exe`.

## Linux

Um ficheiro de 5,6 MB. Os itens são do utilizador: ficheiros temporários em
`/tmp` e `/var/tmp` (só os seus, sem alterações há um dia), miniaturas
(`~/.cache/thumbnails`), caches de shaders do Mesa e da NVIDIA, o lixo
(`~/.local/share/Trash`) e as caches dos browsers (em `~/.config` e `~/.cache`;
o Firefox também do Snap e do Flatpak), e os gestores de pacotes acima.

## Fases

1. Feito: ficheiros temporários do Windows e do Linux, relatórios de erros,
   despejos de memória, miniaturas, caches de shaders, a Reciclagem e as caches
   dos browsers; analisar, marcar e limpar.
2. Feito: as caches dos gestores de pacotes, pelos comandos de cada um: Scoop,
   Chocolatey, pip, npm, Yarn, pnpm, Go, NuGet, Cargo e vcpkg; apt, dnf,
   zypper, pacman, Flatpak e Snap em Linux.
3. Feito: atalhos inválidos (menu Iniciar, ambiente de trabalho, barra de
   tarefas, Enviar para, itens recentes; ficheiros `.desktop` e ligações do
   Linux), para a Reciclagem.
4. Feito: entradas inválidas do registo (desinstalação, arranque, App Paths,
   MuiCache, Abrir com, SharedDLLs, pastas do instalador, tipos de letra; desde 2026-11-22 ficheiros de ajuda, sons e
   regras da firewall),
   guardadas num `.reg` antes de saírem.
