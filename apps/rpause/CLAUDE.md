# rpause — pausador de programas portátil em Rust

Fecha ou suspende por algum tempo os programas que o utilizador marca e volta a iniciá-los depois, todos ou só
alguns, como estavam. Um único executável (1,9 MB em Windows). Pedido do utilizador (2026-12-10): lista com caixas,
botões por categoria, guardar a linha de comando antes de interromper, KILL PROCESSES (linhas a vermelho) e RESTART
PROCESSES (a verde); Suspender como segunda opção. Funcionalidades no `README.md`.

Decidido nesse dia:
- Fechar com `WM_CLOSE`/`SIGTERM` e forçar só depois de esperar; Suspender pelo `NtSuspendProcess`/`SIGSTOP`.
- Guardar a pasta de trabalho; voltar a iniciar como utilizador normal (nunca elevado; ver abaixo os elevados).
- Agrupar por programa e voltar a iniciar só a raiz de cada grupo.
- Nunca mostrar o sistema, o próprio rpause nem, por omissão, o Explorador.
- Estado no disco (`paused.txt`); Windows primeiro, Linux também (`/proc`).

Decidido no mesmo dia, a pedido do utilizador (administrador, mais processos e serviços, nunca nada crítico):
- Ficheiro › Reiniciar como administrador e `--admin` (`rt_sys::win::restart_elevated`, como o rclean). Sem elevação,
  os elevados e os serviços aparecem bloqueados ("Só como administrador").
- O utilizador do dia a dia (`miguel`) não tem privilégios: o UAC eleva com a conta `Admin`. Por isso "meu"
  (`procs::details().mine`) é o utilizador do Explorador da sessão, não a conta do rpause; o rpause elevado recebe
  `--data-dir` com a pasta do utilizador; "Iniciar com o Windows" fica desligado quando `procs::other_account()`.
- Voltar a iniciar "como estava" (`Rights` em cada `again`): os do utilizador pelo pai não elevado ou pelo Explorador,
  nunca herdando a elevação do rpause, e com o ambiente do utilizador do pai (`procs::start`; com o do `Admin` o browser abria um perfil novo, vazio); os elevados elevados (o rpause tem de estar, pai = ele próprio); os de outro
  utilizador só pelo pai original.
- Serviços: de terceiros + `SAFE_SERVICES` do Windows; nunca software de segurança (`SECURITY`, `SECURITY_NAMES`, por
  palavra inteira em pastas e empresa), também nos processos. Parar = parar (antes os dependentes ativos, todos
  listáveis, guardados e iniciados depois por ordem inversa; se falhar, os já parados voltam a iniciar). A pedido do
  utilizador, botões próprios: STOP SERVICES e RESTART SERVICES (sem suspender serviços); KILL/SUSPEND/RESTART
  PROCESSES só mexem em programas. O processo de um serviço nunca se suspende nem termina.
- A pedido do utilizador: sem privilégios, só a lista dos programas (nada de serviços: lista, botões, tipo, menus);
  com privilégios, dois painéis: os programas em cima e, por baixo, a barra STOP/RESTART SERVICES e a lista dos
  serviços. `App.rows` tem os programas e, desde `split`, os serviços; `scroll`/`service_scroll`,
  `page`/`service_page`; `Layout.service_bar`/`service_list`/`service_track`; `commands::menu_tree_for(admin)`.

## Comandos

```powershell
./dev.ps1 build --profile release-small -p rpause
./dev.ps1 test -p rpause         # 33 testes
./dev.ps1 clippy -p rpause --all-targets
./dev.ps1 test -p rpause --lib screenshots '--' --ignored   # apps/rpause/target/screens/*.png (here.png = este PC a sério)
```

Em Linux (WSL, `CARGO_TARGET_DIR=$HOME/rt-target`) os mesmos com `cargo`.

## Arquitetura (`src/`)

- Os processos vêm do `rt_sys::procs` (partilhado com o `rt-scoop`/rscoop-cli `update --restart`):
  - `processes`, `details` (dono, elevado, sessão, memória, hora de início), `launch_of` (linha de comando e pasta, pelo
    PEB), `close_within` (`WM_CLOSE` e espera; força só se não ficou janela ativa), `end`, `suspend`/`resume`.
  - `alive(id, started)`: o mesmo processo, não um id reutilizado.
  - `start(launch, parent)`: com `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, herda o token do pai (sem pai: o Explorador).
  - `company(path)`: a empresa da informação de versão.
- Os serviços vêm do `rt_sys::services` (Windows; vazio em Linux): `list`, `dependents`, `stop`, `pause`, `resume`,
  `start` (esperam até `SERVICE_WAIT`), `program` (o executável da linha de comando do serviço).
- `category.rs` — `Category` (Browsers…Other, Services), `of(exe)` por uma tabela de nomes.
- `model.rs`:
  - `Proc`, `Filter` (`admin`, `service_pids`), `shown`: ids ≤ 4, `SYSTEM`, `SHELLS`, segurança, processos de
    serviços, programas da pasta do Windows que não são do utilizador e, sem `admin`, outra sessão/utilizador ficam
    de fora.
  - `Group.locked` (sem direitos: não se marca) e `Group.service` (`Svc`); `service_groups`, `service_shown`,
    `microsoft` (pela empresa; sem ela, pela pasta do Windows), `security`, `Rights`.
  - `group`: por programa. Um filho pertence ao grupo do pai se for o mesmo exe ou estiver na pasta do pai, salvo
    pastas partilhadas (`shared_dir`).
  - `agains`: o que voltar a iniciar (raízes, sem linhas repetidas; `by` = outro programa pausado que o inicia, e
    `to_start` salta-o).
  - `still_closing`: algum dos pids guardados ainda corre.
- `state.rs` — `Paused` (`mode` Closed/Suspended, `pids` com hora de início, `again`/`again-admin`/`again-other`,
  `service`, `dependent`); `paused.txt` em blocos `[paused]`, escrito antes de agir (tmp + rename).
- `snapshot.rs` — `take()` num fio (`Snapshot`: processos, serviços com a empresa em cache, pids dos serviços);
  `admin()`; nomes pela descrição do executável (`Names`).
- `app.rs`:
  - `Item` (grupo a correr e/ou registo `paused`), `Status`, linhas por categoria.
  - `refresh` junta grupos e registos. Um registo `Closed` cujos pids antigos ainda correm fica `NotClosed`.
  - `to_pause`, `to_restart` (os marcados em pausa, senão todos), `to_end`.
- `page.rs` — `PausePage`:
  - `pause`, `restart`, `forget`, trabalho em até 8 fios, eventos com geração.
  - Um `NotClosed` mantém o registo (2026-12-10): o Chrome com 191 processos demorava mais do que os 10 s e
    desaparecia da lista.
  - `start_again` espera que os pids antigos acabem antes de iniciar: um browser entregaria a linha de comando à
    instância que está a sair. `parent_for` escolhe o pai pelos `Rights`.
  - `service_plan` recusa parar um serviço de que dependa outro que o rpause não lista; `stop_service`,
    `start_service`. `pause(mode, force, services)`, `restart(services)`.
- `ui/view.rs` — barra de ações (KILL vermelho, SUSPEND destaque, RESTART verde), botões por tipo, colunas
  Programa/Processos/Memória/Estado, painel de detalhes (≥ 860 px), barra de estado.
- `main.rs` (com `input.rs`, `menus.rs`, `render.rs`) — janela, modo residente, olha de novo a cada 3 s com a janela
  visível.
- `settings.rs` — tema, língua, janela, marcas (`ticks`, por chave ou nome do exe; serviços pela chave
  `service:<nome>`), mostrar segundo plano/Explorador/serviços (`services=0` esconde), colunas.
- `i18n/strings.txt` — 10 línguas (testes: todas as chamadas `tr`/`tf`, menus, teclas de acesso únicas, desenho
  sem falhas).

## Regras

- Só fecha o que o utilizador marca; fechar pede confirmação, Terminar já também.
- Escrever o registo no disco antes de fechar ou suspender; não o largar enquanto o programa não for iniciado de novo
  ou esquecido.
- Testes com processos verdadeiros só com programas lançados dentro do projeto (Bitdefender), nunca do `%TEMP%`.
- Qualquer string visível nova precisa de linha completa em `strings.txt`.
- `README.md` e `README.pt.md` são atualizados em conjunto.

## Git

Faz parte do monorepo `rust-tools`: ver o `CLAUDE.md` da raiz.
