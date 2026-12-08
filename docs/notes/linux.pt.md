# Testar em Linux

Nota: o WSL foi reinstalado em 2026-11-25 (Ubuntu 26.04); confirmar que ~/xkb existe antes de o usar.

O WSL corre X11 e Wayland, mas não simula tudo: o winit em X11 precisa da `libxkbcommon-x11`, e o ícone
de notificação precisa de um anfitrião StatusNotifierItem, que o WSL não tem. Em Wayland, a barra de título
(`wayland-csd-adwaita`) faz o `weston` do WSLg cair com `signal 11` em cerca de 1 arranque em 4, e o cliente
acaba com `Broken pipe`: ver `/mnt/wslg/stderr.log`. Não é erro das aplicações; testar com `WAYLAND_DISPLAY=`.

No Ubuntu do WSL: compilar com `CARGO_TARGET_DIR=$HOME/rt-target` (fora de `/mnt`, e o `/tmp` perde-se entre
chamadas). A `libxkbcommon-x11` e a `libxcb-xkb1` estão extraídas sem sudo em `~/xkb` (`apt-get download` e
`dpkg -x`, mais a ligação `libxkbcommon-x11.so` → `.so.0`): correr com
`LD_LIBRARY_PATH=$HOME/xkb/usr/lib/x86_64-linux-gnu`.
