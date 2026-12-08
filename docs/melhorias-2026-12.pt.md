# Melhorias de dezembro de 2026: rpad, rclean/rcare, rpack, rview

Pedido do utilizador a 2026-12-04, com dois documentos de apoio em `E:\Projects\AI\Claude`:
`rView-preview.docx` e `Compare_Compress_Tools.docx` (capturas do 7-Zip, 7-Zip-zstd, PeaZip, NanaZip e rpack).
**Estado (2026-12-04): os quatro pontos estão feitos, com commit e push** (`2d88cb3`, `e0ed0d6`, `ff2de6e`,
`dd74aed`, `c63ab4e`, `5f2d50c`). Experimentados depois: o rpad a gravar em `H:` (partilha de rede) e o
`pre_uninstall` do `bucket/rview.json` com um `rview.exe` falso (só corre `--unregister` com `$cmd = 'uninstall'`,
sem saída). **Ordem combinada:** rpad → rclean/rcare → rpack → rview. Cada ponto termina com testes,
clippy, verificação visual e commit só com aprovação. Respostas em português europeu.

## 1. rpad: o cursor fica preso ao gravar

**Feito em 2026-12-04, commit `2d88cb3`:** medido (HDD ~40 ms; partilha de rede 40–300 ms para 1 KB;
SSD ~7 ms) e gravação passada para uma thread (`apps/rpad/src/app/saver.rs`). Experimentado na janela com um ficheiro
em `H:`: o que se escreve logo a seguir ao Ctrl+S entra, o separador fica com alterações e o ficheiro fica certo.

Sintoma: ao gravar um ficheiro pequeno, o editor parece preso um pouco até devolver o cursor.

Causa provável (por confirmar a medir): `apps/rpad/src/io/file.rs`, `write_bytes` escreve um temporário,
faz `sync_all()` (FlushFileBuffers) e `ReplaceFileW`, tudo na thread da janela. Num disco mecânico e com o Bitdefender
a analisar o ficheiro novo, a espera pode ser de centenas de ms. Ver também se o vigia de alterações (`NoticeReload`,
`stamp`) reage à própria gravação.

Plano: medir cada passo (encode, criar, escrever, `sync_all`, `ReplaceFileW`, `stamp`); depois passar a gravação para
uma thread, com o documento marcado "a gravar" (sem bloquear a edição) e sem perder a garantia de não corromper o
ficheiro. Ter em conta "gravar tudo", fechar com alterações e a recuperação após crash.

## 2. rclean e rcare: ferramentas de IA

Alvos novos em `crates/rt-clean/src/targets.rs` (servem os dois). Medido neste PC:

| Pasta | Tamanho | Tipo |
|---|---:|---|
| `%APPDATA%\Codex\web` | 500 MB | cache do navegador embutido (ver o conteúdo: deve ser `Cache`, `Code Cache`, `GPUCache`… lá dentro) |
| `%APPDATA%\Claude\Cache`, `Code Cache`, `GPUCache`, `GrShaderCache`, `Crashpad` | ~50 MB | caches |
| `%LOCALAPPDATA%\Claude\logs`, `%LOCALAPPDATA%\Codex\Logs` | ~50 MB | registos |
| `%TEMP%\claude`, `%LOCALAPPDATA%\claude-cli-nodejs\Cache` | ~4 MB | temporários |

**Nunca entram** (decidido pelo utilizador): históricos e dados de trabalho — `~\.claude\projects`,
`~\.claude\file-history`, `~\.claude\todos`, `~\.codex\sessions`, `~\.codex\archived_sessions`,
`%APPDATA%\Claude\claude-code`, `claude-code-sessions`, `local-agent-mode-sessions`, `uv-runtime`,
`Claude Extensions`, `IndexedDB`, `Local Storage`, `Partitions`. Na dúvida, fora.

Cuidados: os ficheiros podem estar em uso com a aplicação aberta (saltar os bloqueados, como nos browsers); ver como
os alvos dos browsers baseados em Chromium já tratam `Code Cache`/`GPUCache` e reutilizar. Procurar também o
equivalente em Linux (`~/.config/Claude`, `~/.cache`) se existir. Atualizar READMEs (en/pt) e textos em
`strings.txt` das duas aplicações. Verificar o `snapshot` do serviço (`rt-clean/src/snapshot.rs`) se os alvos mudam
de forma.

## 3. rpack

### 3a. Colunas

- **Navegação de pastas:** acrescentar Criado, Comentário (descrição do ficheiro, como o 7-Zip — ver o que ele mostra;
  pode ficar vazio), Pastas e Ficheiros (contagem dentro de cada pasta, calculada em segundo plano).
- **Dentro de um arquivo:** Criado, Acedido, Modo (`drwxr-xr-x`), Utilizador, Grupo, UID, GID, Ligação simbólica,
  Ligação física, Características (como o 7-Zip: ex. `5 GNU ASCII`, atributos Windows, `Encrypt`…), Comentário,
  Dispositivo maior/menor, Pastas. Preencher só onde o formato guarda o dado (tar quase tudo; zip pouco; 7z atributos e
  datas). Hoje há Size, Packed, Modified, Method.
- Ver › Colunas para escolher as visíveis (gravado nas definições), como o 7-Zip (clique direito no cabeçalho).
  Por omissão mostrar as de hoje mais as que tiverem dados.
- Referência visual: imagens 1–5 (pastas) e 6–10 (Silesia corpus `mozilla.bz2`) do documento.

### 3b. Menu de contexto do Explorador como o do 7-Zip

Submenu "rpack" (imagens 16 e 17):

- Sobre um arquivo: Abrir arquivo, Extrair ficheiros…, Extrair aqui, Extrair para "nome\", Testar arquivo.
- Sobre qualquer ficheiro/pasta: Adicionar ao arquivo…, Comprimir e enviar por email…, Adicionar a "nome.7z",
  Comprimir para "nome.7z" e enviar, Adicionar a "nome.zip", Comprimir para "nome.zip" e enviar.
- Submenu CRC SHA: CRC-32, CRC-64, XXH64, MD5, SHA-1, SHA-256, SHA-384, SHA-512, SHA3-256, BLAKE2sp, `*` (todos),
  "SHA-256 -> nome.sha256" e "Testar arquivo: soma" (verificar contra um `.sha256`).

Sem DLL: submenus em cascata por registo em `HKCU` (`ExtendedSubCommandsKey`/`SubCommands` em
`Software\Classes\*\shell` e `Directory\shell`), com linhas de comando do rpack (`--extract-here`, `--hash sha256`,
…). Ver o que `crates/rt-ui/src/explorer.rs` e `apps/rpack/src/assoc.rs` já fazem, e mostrar o resultado das somas no
diálogo de hashes existente (imagem 15). Seleções múltiplas: o Explorador lança uma instância por ficheiro com
`MultiSelectModel` — juntar numa só (instância única/`hand_off`). Texto do "Enviar por email": MAPI ou abrir o
cliente de correio com o anexo (`MAPISendMail`).

## 4. rview: pré-visualização no Outlook e no Explorador

**Feito em 2026-12-04, verificado pelo utilizador no Outlook e no Explorador, commits `c63ab4e` e `5f2d50c`:** crate
`apps/rview/preview` (`rview_preview.dll`), embebido no `rview.exe` (`embed` no `Cargo.toml`, `RT_EMBED` no `build.rs`)
e escrito em `%LOCALAPPDATA%\rview\preview` pelo `--register`. O Explorador prendia-se porque o `prevhost` chama o handler numa thread de um pool sem
ciclo de mensagens: a janela passou a ter uma thread própria (ver `apps/rview/CLAUDE.md`). Corre com integridade baixa,
sem `DisableLowILProcessIsolation`. Commit `c63ab4e`. Depois (pedido do utilizador): o motor de documentos passou para o crate `apps/rview/engine` e a DLL mostra também Markdown e CSV (classes para HTML e texto, não registadas).

Diagnóstico (2026-12-04): `UserChoice` de `.pdf` = `rview.pdf`, mas **não há nenhum preview handler de PDF
registado neste PC** (`HKLM\…\PreviewHandlers` sem PDF; nem `rview.pdf`, nem `ChromePDF…` têm
`ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}`). O Outlook mostra "This file cannot be previewed because there is
no previewer installed for it". Ser o predefinido não chega.

Plano: um preview handler próprio — crate `cdylib` (ex. `apps/rview-preview` ou dentro do rview) com COM
`IPreviewHandler`, `IInitializeWithStream` (o Outlook dá um stream; também `IInitializeWithFile`), `IObjectWithSite`,
`IOleWindow`, `IPreviewHandlerVisuals` (cores/tema). Corre no `prevhost.exe` (64 bits). Desenho das páginas com o
mesmo motor do rview (`Windows.Data.Pdf`, WinRT), numa janela filha com scroll. Registo só em HKCU: `CLSID\{…}`
(`InprocServer32`, `ThreadingModel=Apartment`, `AppID` do prevhost), `ShellEx\{8895…}` na `rview.pdf` e em `.pdf`,
e a lista `PreviewHandlers`; opção no rview para registar/retirar e `--unregister` a limpar. Depois, opcionalmente,
Markdown, CSV e texto. Cuidados: nada de pânicos a atravessar a fronteira COM (`catch_unwind`), não bloquear o
Outlook, DLL pequena, Bitdefender (DLL nova carregada por outro processo). Testar no Explorador (painel de
pré-visualização, Alt+P) e no Outlook com o anexo das capturas.

## Este PC

Ver `CLAUDE.md` da raiz e a skill `rust-build`: `./dev.ps1` (MSVC portátil; passar `'--'` entre aspas),
`$env:CARGO_INCREMENTAL="0"`, testes com `TEMP`/`TMP` em `target\tmp`, clippy também no WSL. Commit, push e release só com
aprovação explícita.
