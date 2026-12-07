# SETTColor

![SETTColor](docs/screenshot.png)

Utilitário Windows 64-bit que troca saturação/digital vibrance e, opcionalmente, resolução quando um jogo ganha foco — e restaura tudo ao sair. Reescrita em Rust do [vibranceGUI](https://github.com/juv/vibranceGUI), sem a DLL C++ fechada.

## Status

- **AMD (ADL)**: testado em RX 5700 XT, driver 32.0.21045.29003. Saturação, brilho, contraste e matiz.
- **NVIDIA (NVAPI direto)**: implementado, **não validado em hardware NVIDIA** nesta máquina. Use [`docs/nvidia-test-checklist.md`](docs/nvidia-test-checklist.md).
- Um backend por execução. Em máquina híbrida, force `gpu` no config se necessário.

## Requisitos

- Windows 10/11 x64.
- Driver AMD (ADL) ou NVIDIA (NVAPI).
- Para compilar: Rust estável com toolchain MSVC.

## Compilar e rodar

```bash
cargo build --release
target/release/settcolor.exe
```

Build de desenvolvimento:

```bash
cargo run
```

Diagnóstico sem abrir a UI:

```bash
cargo run -- --diagnose
```

Saída de exemplo:

```
ADL: ok
NVAPI: backend indisponível: nvapi64.dll: LoadLibraryExW failed
2 display(s) via Amd
Amd  \\.\DISPLAY1  SPRO24  primary=true ...
```

## Uso

- **Desktop**: valores aplicados quando nenhum perfil está em foco.
- **Perfis**: escolha o `.exe` (ou um processo em execução). Cada perfil tem valores por monitor.
- **Saturação/Brilho/Contraste/Matiz**: só aparecem os atributos suportados pela GPU. O botão **Padrão** volta ao valor do driver.
- **Resolução**: opcional por perfil; aplica no monitor da janela do jogo e restaura ao sair.
- **Perfis ON/OFF** (`Ctrl+Alt+V`): quando OFF, mantém o perfil Desktop aplicado até você focar um jogo novamente.
- **Trocar de perfil** (`Ctrl+Alt+C`): passa para o próximo perfil da lista. Ambos os atalhos podem ser alterados em Configurações, inclusive F1–F12 sozinhos, ou removidos com a lixeira; use **Reiniciar agora** para aplicar.
- **Bandeja**: clique esquerdo no ícone mostra a janela. Menu: **Mostrar** e **Sair**. Fechar a janela esconde para a bandeja.
- **Autostart**: em Configurações, via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, sem admin.
- **Importação na primeira execução:** se encontrar `vibranceGUI.ini` + `applicationData.xml`, oferece converter os perfis. Não há mais botão manual.

## Arquivos

- Config: `%APPDATA%\SETTColor\config.json`
- Log: `%APPDATA%\SETTColor\settcolor.log`
- Marcador de import: `%APPDATA%\SETTColor\imported`

## Limitações conhecidas

- NVIDIA brilho/contraste não existe via NVAPI; a UI esconde.
- HDR não é tratado de forma especial.
- Fechar o app à força (Task Manager) não restaura a saturação; inicie-o de novo para reaplicar o Desktop.
- Resolução em fullscreen exclusivo pode ser sobrescrita pelo jogo; a restauração ao sair continua valendo.
- Um backend por execução (escolha em Configurações, requer reiniciar).

## Estrutura

```
src/
  main.rs        # entrada, single instance, worker thread, bandeja
  app.rs         # UI egui, sidebar, editor, configurações
  backend/       # AMD (ADL) e NVIDIA (NVAPI)
  config.rs      # config.json, defaults, paths
  model.rs       # atributos, displays, ranges
  profile.rs     # detecção de processo em foco
  worker.rs      # máquina de estado de perfis/cores/resolução
  events.rs      # hotkeys e eventos de sistema
  import.rs      # importação do vibranceGUI antigo
  resolution.rs  # troca/restauração de resolução
  tray.rs        # bandeja Win32
  autostart.rs   # início com Windows
  i18n.rs        # PT-BR/EN
  theme.rs, widgets.rs, icons.rs, branding.rs, logging.rs, processes.rs, single_instance.rs
assets/icon.ico
tests/fixtures/  # arquivos do vibranceGUI usados nos testes de import
```

Licença: não definida.
