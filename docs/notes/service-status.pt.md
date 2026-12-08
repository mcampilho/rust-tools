# Serviço com privilégios: estado

`apps/rtsvc` (serviço do Windows `RustToolsSvc`; fora da regra do sufixo `-cli`: é um serviço, com comandos
`install`, `uninstall`, `status`, `console`, `run`) e o crate `crates/rt-svc` (protocolo, cliente, pipe, verificação
de pastas). Qualquer utilizador lê o sistema todo através dele; só um cliente elevado altera (decidido no token que
chega pelo pipe). O desenho, o protocolo e o modelo de ameaças estão em `docs/service.md` (e `.pt.md`); as
atualizações continuam em cada aplicação. Feito: o esqueleto (pipe com DACL próprio, níveis User/Elevated, verificação do
servidor pelo cliente, `install`/`uninstall`/`status`/`console`, verificação de pasta segura) e `ScanVolume` (o
`rt_scan::scan_with` usa o serviço antes de ler o NTFS por si, se a aplicação não está elevada; `rt_scan::wire`
leva a árvore). Fotografias (`rtsvc/src/snapshots.rs`: `Store`, `tick` do agendador, ficheiros .snap numa pasta só para administradores; kinds.rs; idle.rs: parado = CPU < 33 % e na corrente, porque a sessão 0 não vê o teclado; watch.rs: o registo dos programas marca a fotografia como suja): programs (`rt_inst::snapshot`, filtrada pelo nível: um utilizador vê a máquina e o que é seu) e clean (`rt_clean::snapshot`: só tamanhos dos alvos `admin`). O rinst usa-a na primeira leitura se não está elevado; o rclean mostra tamanhos nas linhas que precisam de administrador (Item::known). Sem indicador na janela de que veio do serviço, nem botão para a ignorar (as leituras seguintes são ao vivo). Os motores do rclean e do rinst passaram para crates/rt-clean e crates/rt-inst. Tarefas (`jobs.rs`/`work.rs`, só `Elevated`: `Clean` por id de alvos `admin` de ficheiros, `UninstallMsi` por código de produto da máquina; cliente em `rt_svc::client::Client::submit_job`), sem uso ainda nas janelas do rclean e do rinst. Endurecimento: `crates/rt-svc/tests/fuzz.rs` (descodificadores com bytes aleatórios e mutações); por fazer: restringir os privilégios do serviço e experimentar as tarefas numa máquina elevada. O `apps/rtsvc/CLAUDE.md` tem os módulos.
- Testes do pipe em `crates/rt-svc/tests/pipe.rs` (servidor e cliente no mesmo processo, pipes de nome único);
  `rtsvc console` corre o serviço como o utilizador no pipe de desenvolvimento. `install`/`uninstall`/serviço real
  só se experimentam elevados (o utilizador instalou, correu e desinstalou o serviço; tarefas por experimentar).
- `Everyone:(F)` na raiz `C:\` (como neste PC) faz a verificação recusar qualquer pasta em `C:`, `Program Files`
  incluída: ver `docs/service.md` §9.
