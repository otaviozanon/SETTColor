# SETTColor — reescrita Rust do vibranceGUI

Data: 2026-12-06
Status: aprovado para planejamento

## 1. Contexto

O [vibranceGUI](https://github.com/juv/vibranceGUI) é um utilitário Windows em C#/WinForms (x86) que troca o Digital Vibrance da NVIDIA e a Saturação da AMD quando um jogo ganha foco, restaurando o valor do desktop ao sair. Também troca resolução por perfil.

Problemas encontrados no original:

- Depende de `vibranceDLL.dll` binária, 32-bit, C++ fechada, sem fonte e sem licença clara.
- Sem LICENSE no repositório; não é seguro portar o código.
- Versão x86; no AMD usa caminho ADL 32/64 improvisado.
- Range AMD fixo em 100–300 na UI, mas o driver atual reporta 0–200 (bug confirmado na RX 5700 XT).
- Perfis são casados só pelo nome do executável (colisão entre jogos com mesmo nome).
- Perfis com arquivo ausente são apagados em silêncio.
- Sem hotkey, sem perfis por monitor, sem controle de cor além de saturação.
- Config em INI + XML separados, sem versão de schema.

Objetivo: substituto nativo em Rust, 64-bit, sem DLL de terceiros, com backend NVIDIA via NVAPI direto, backend AMD via ADL, UI modernizada, perfis por monitor e mais controle de cor.

## 2. Escopo

### v1 (entra)

- Backends AMD (ADL) e NVIDIA (NVAPI) por chamada direta às DLLs do driver.
- Perfil Desktop (padrão) e perfis por aplicativo.
- Cores por monitor: saturação, brilho, contraste, matiz — conforme capabilities do backend.
- Troca/restauração de resolução por perfil.
- Opções globais: afetar só monitor primário, nunca trocar resolução, autostart.
- Hotkey global `Ctrl+Alt+V` para ligar/desligar boost.
- Bandeja com Mostrar / Boost / Autostart / Sair.
- Seletor de processo em execução e seletor de arquivo .exe.
- Importação da config antiga (`vibranceGUI.ini` + `applicationData.xml`).
- UI PT-BR/EN automática.
- Instância única.

### Fora de escopo (v1)

- Intel iGPU, Linux, macOS.
- Brilho/contraste NVIDIA (não exposto por NVAPI; gamma ramp do Windows fica para depois).
- HDR-aware / calibração de cor.
- Instalador, auto-update, assinatura de código.
- Múltiplos backends simultâneos (ex.: cor na iGPU e na dGPU ao mesmo tempo).
- Detecção de jogo que não seja por janela em foco.
- Editor de hotkey (fixo na v1; campo no config permite mudar manualmente).
- Traduções além de PT-BR e EN.

## 3. Stack e estrutura

Workspace Cargo:

```
SETTColor/
├─ Cargo.toml            # workspace
├─ crates/
│  ├─ settcolor-core/    # lib: sem UI
│  │  ├─ backend/        # amd.rs, nvidia.rs, detect.rs, mod.rs
│  │  ├─ config.rs
│  │  ├─ profile.rs
│  │  ├─ import.rs
│  │  ├─ resolution.rs
│  │  ├─ watcher.rs
│  │  └─ worker.rs
│  └─ settcolor-app/     # bin: settcolor.exe
│     ├─ ui/
│     ├─ tray.rs
│     ├─ hotkey.rs
│     └─ i18n.rs
├─ docs/
└─ README.md
```

Dependências (últimas estáveis):

- `eframe` / `egui` — UI. AccessKit habilitado por padrão.
- `windows` — Win32 (hook, registro, resolução, ícones, mutex).
- `libloading` — carregar `nvapi64.dll` e `atiadlxx.dll` em runtime.
- `serde`, `serde_json` — config.
- `quick-xml` — import do XML antigo.
- `tray-icon` — bandeja.
- `rfd` — diálogos nativos de arquivo.
- `winreg` — autostart.

Sem versões fixadas no spec; travar no `Cargo.lock` na implementação.

## 4. Arquitetura

### Threads

1. **UI (main)** — eframe. Não chama driver. Envia `Command` e lê `AppState`.
2. **Worker** — dono exclusivo dos handles NVAPI/ADL. Aplica cores/resolução, persiste config, mantém estado ativo.
3. **System events** — `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT)` e `RegisterHotKey` no mesmo loop `GetMessage`. Emite `SystemEvent` para o worker. Nunca bloqueia.

Comunicação por `std::sync::mpsc`. UI acorda via `egui::Context::request_repaint()` após receber estado.

### Fluxo de ativação

```
foreground muda
  → system thread: PID + HWND
  → worker: resolve process path/nome (QueryFullProcessImageNameW)
  → debounce 150 ms (descarta eventos intermediários)
  → match de perfil (path exato > nome do exe, case-insensitive)
  → se perfil:
       - se mudou de perfil: restaura resolução anterior, se havia
       - aplica cores do perfil por display (ausente → valor do Desktop)
       - aplica resolução do perfil no display da janela, se habilitada
     se não é perfil:
       - restaura resolução anterior
       - aplica cores do Desktop
  → publica estado na UI
```

Aplicação idempotente: valor já igual não gera chamada ao driver.

### Estado

```
AppState {
  backend_status, displays[], active_profile, boost_enabled,
  hotkey_status, config, last_error
}
```

## 5. Backends

Trait em `settcolor-core::backend`:

```rust
trait ColorBackend: Send {
    fn vendor(&self) -> Vendor;
    fn displays(&mut self) -> Result<Vec<Display>>;
    fn get(&mut self, display: &str) -> Result<ColorValues>;
    fn set(&mut self, display: &str, values: &ColorValues) -> Result<()>;
}
```

Resolução é responsabilidade do Windows, não do vendor: módulo `resolution.rs` compartilhado
(`EnumDisplaySettingsExW`, `ChangeDisplaySettingsExW`), usado pelo worker.

`Display`:

```rust
struct Display {
    device: String,          // "\\.\DISPLAY1"
    name: String,            // nome amigável do monitor
    primary: bool,
    caps: Caps,              // quais atributos suporta
    ranges: HashMap<Attr, Range>, // min/max/default/step lidos do driver
}
```

`ColorValues` é um mapa `Attr → i32` só com atributos presentes (ausente = não tocar).

### Detecção de GPU

1. Tentar NVAPI (`nvapi64.dll`) — se inicializar e enumerar display ativo, candidato.
2. Tentar ADL (`atiadlxx.dll`) — idem.
3. Um candidato → usa.
4. Dois candidatos (laptop híbrido) → usa o que reporta display ativo; setting `gpu: "auto" | "amd" | "nvidia"` permite forçar.
5. Nenhum → UI abre com banner de erro, controles desabilitados, botão "copiar diagnóstico". Não fecha sozinho.

### AMD (ADL)

DLL: `atiadlxx.dll` (64-bit, System32).

Chamadas: `ADL_Main_Control_Create`, `ADL_Adapter_NumberOfAdapters_Get`, `ADL_Adapter_AdapterInfo_Get`, `ADL_Adapter_Active_Get`, `ADL_Display_DisplayInfo_Get`, `ADL_Display_ColorCaps_Get`, `ADL_Display_Color_Get`, `ADL_Display_Color_Set`, `ADL_Main_Control_Destroy`.

- `ADL_Display_Color_Get(adapter, display, attr, &current, &default, &min, &max, &step)` — 8 argumentos. Assinatura confirmada na doc oficial.
- Atributos: brilho `1<<0`, contraste `1<<1`, saturação `1<<2`, matiz `1<<3`.
- Ranges vêm do driver (na RX 5700 XT: saturação 0–200, default 100).
- Display identificado por `displayID.iDisplayLogicalIndex` + adapter index; nome do Windows vem de `strDisplayName` (`\\.\DISPLAY1`).
- Buffers alocados pelo callback `ADL_Main_Memory_Alloc`; liberar com `ADL_Main_Memory_Free`/`LocalFree`.

### NVIDIA (NVAPI)

DLL: `nvapi64.dll` (System32). Único export usado: `nvapi_QueryInterface`.

IDs (hex, documentados publicamente):

| Função | ID |
|---|---|
| `NvAPI_Initialize` | `0x0150E828` |
| `NvAPI_EnumNvidiaDisplayHandle` | `0x9ABDD40D` |
| `NvAPI_GetAssociatedNvidiaDisplayHandle` | `0x35C29134` |
| `NvAPI_GetAssociatedDisplayOutputId` | `0xD995937E` |
| `NvAPI_GetDVCInfoEx` | `0x0E45002D` |
| `NvAPI_SetDVCLevelEx` | `0x4A82C2B1` |
| `NvAPI_GetHUEInfo` | `0x95B64341` |
| `NvAPI_SetHUEAngle` | `0xF5A0F22C` |

- DVC = saturação. Struct `NV_DISPLAY_DVC_INFO_EX { version, currentLevel, minLevel, maxLevel, defaultLevel }`; `version = size | 0x10000`.
- HUE = matiz. Struct `NV_DISPLAY_HUE_INFO { version, currentHueAngle, defaultHueAngle }`.
- `outputId` por display via `GetAssociatedDisplayOutputId`; `0` como fallback.
- Brilho/contraste: `caps` = false. UI esconde.
- Laptop: não rejeitar de saída. Tentar; se o driver recusar, mostrar erro real do NVAPI em vez da mensagem fixa antiga.
- Struct layout conferido com `size_of` em teste; status NVAPI logado por código.

### Resolução

- `EnumDisplaySettingsExW` para listar modos do display; `ChangeDisplaySettingsExW` com `CDS_UPDATEREGISTRY | CDS_NORESET` e depois `ChangeDisplaySettingsExW(null, null, ...)` para aplicar, igual ao original.
- Snapshot do modo atual por display antes da primeira troca; restauração aplica o snapshot.
- Falha em trocar resolução não impede a troca de cor; banner com o código de erro.

## 6. Config

Arquivo: `%APPDATA%\SETTColor\config.json`.
Escrita atômica: grava `config.json.tmp`, faz flush, renomeia. Config corrompida → move para `config.json.bak-<timestamp>` e inicia com defaults.

```json
{
  "version": 1,
  "gpu": "auto",
  "language": "auto",
  "hotkey": "Ctrl+Alt+V",
  "autostart": false,
  "affect_primary_only": false,
  "never_change_resolution": false,
  "desktop": {
    "colors": {
      "\\\\.\\DISPLAY1": { "saturation": 100 },
      "\\\\.\\DISPLAY2": { "saturation": 100 }
    }
  },
  "profiles": [
    {
      "name": "Counter-Strike 2",
      "path": "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\bin\\win64\\cs2.exe",
      "exe": "cs2",
      "colors": {
        "\\\\.\\DISPLAY1": { "saturation": 160, "brightness": 52 }
      },
      "resolution": { "width": 1920, "height": 1080, "refresh": 144 }
    }
  ]
}
```

Regras:

- Primeira execução: valores atuais do driver são lidos e gravados como Desktop, para o app não alterar nada sem o usuário mexer.
- Cor de display ausente no perfil herda o valor do Desktop.
- Display ausente do config (monitor novo) → usa valor atual do driver até o usuário salvar.
- `affect_primary_only = true` → só o display primário recebe valores de perfil e Desktop; demais intocados.
- `resolution` é aplicado no display onde está a janela do jogo; `null` = não trocar.
- Valores são nativos do driver; a UI mostra o range real e um marcador de "padrão".
- Atributo presente no config mas não suportado pelo backend é ignorado com log, sem erro na UI.
- Perfil com arquivo inexistente permanece na lista com ícone de aviso.

## 7. Comportamento

### Matching

1. Caminho completo do `.exe` do processo, comparação case-insensitive.
2. Se não houver, nome do executável sem extensão.
3. Ignora `settcolor.exe`.
4. Primeiro match da lista vence.

### Ativação/restauração

- Ao ativar perfil: snapshot da resolução atual (por display) se o perfil troca resolução.
- Ao sair do perfil: restaura resolução do snapshot e aplica cores do Desktop.
- Ao fechar o app: restaura cores do Desktop e resolução snapshot; depois libera backends.
- `never_change_resolution = true` → nenhuma troca de resolução, cores continuam.

### Boost (hotkey)

- `Ctrl+Alt+V` alterna boost.
- Boost OFF: aplica Desktop e restaura resolução, sem desativar o watcher.
- Boost OFF é temporário: ao focar um perfil, boost volta a ON e o perfil é aplicado.
- Falha ao registrar hotkey → banner na UI, app continua sem hotkey.

### Importação

- Na primeira execução, se existir `%APPDATA%\vibranceGUI\vibranceGUI.ini` e `applicationData.xml`, oferece importar.
- Também acessível pelo menu da UI.
- O import é lido primeiro para um modelo temporário e mostrado num resumo (nº de perfis, valores convertidos). Só grava e aplica após confirmação.
- Lê INI manualmente (4 chaves conhecidas) e o XML com `quick-xml`.
- Conversão de nível antigo para range atual preservando o neutro:
  `novo = default_novo + (antigo - neutro_antigo) * escala`, com escala separada para abaixo/acima do neutro.
  - NVIDIA antigo: neutro 0, max 63, min 0.
  - AMD antigo: neutro 100, max 300, min 0.
  - Vendor de origem inferido pelo maior nível encontrado (≤ 63 → NVIDIA; senão AMD).
- Saturação importada é aplicada em todos os displays; resolução vira `{width, height, refresh}`.
- Falha no import não altera a config atual.

### Autostart

- `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, valor `SETTColor` = `"<caminho>\settcolor.exe" -minimized`.
- Sem admin. Toggle na UI atualiza o registro imediatamente.
- `-minimized` inicia escondido na bandeja.

### Bandeja e instância única

- Fechar a janela esconde para a bandeja; sair só pelo menu.
- Menu: Mostrar, Boost ON/OFF, Autostart, Sair.
- Mutex nomeado `SETTColor~Mutex`; segunda instância mostra mensagem e encerra (mesmo comportamento do original).
- Ícone da bandeja com tooltip do perfil ativo.

### i18n

- `GetUserDefaultUILanguage`: `0x0416` → PT-BR, resto → EN (padrão).
- Setting `language`: `auto | pt-BR | en`.
- Textos em tabela estática; troca em runtime sem reiniciar.

## 8. UI

Layout sidebar + painel de detalhe, tema escuro.

```
┌ SETTColor ────────────────────────┬─────────────────────────────────┐
│ AMD RX 5700 XT        [Boost: ON] │  Desktop                        │
│                                   │  Usado quando nenhum perfil     │
│  GERAL                            │  está em foco.                  │
│  ● Desktop                        │                                 │
│                                   │  ▾ Monitor 1 · SPRO24           │
│  PERFIS                  [ + ]    │    Saturação  ──────●───  100   │
│  ▸ Counter-Strike 2               │    Brilho     ───●──────    0   │
│  ▸ Elden Ring                     │    Contraste  ───●──────    0   │
│                                   │    Matiz      ───●──────    0   │
│  [Adicionar app] [Processos]      │                                 │
│                                   │  ▸ Monitor 2 · DELL E2222HS     │
│                                   │  ☐ Mudar resolução ao focar     │
│                                   │    2560x1440 @ 144 Hz  ▾        │
└───────────────────────────────────┴─────────────────────────────────┘
```

- Sidebar: status/GPU, Desktop, lista de perfis com ícone extraído do `.exe`, botões adicionar/processos.
- Painel: nome editável, caminho, seções colapsáveis por monitor, slider por atributo suportado, botão "padrão" por atributo, resolução.
- Slider mostra valor nativo e posição do default; tooltip com min/max.
- Atributo não suportado não aparece.
- Avisos inline (arquivo ausente, hotkey indisponível, backend falhou).
- Remover perfil pede confirmação.
- Ícones extraídos com `SHGetFileInfoW` + conversão para RGBA; cache em memória.
- Acessibilidade: herda AccessKit do egui; todos os controles alcançáveis por teclado.

## 9. Erros e logs

- Log: `%APPDATA%\SETTColor\settcolor.log`; rotaciona em 1 MB (`settcolor.log.1`).
- Loga: init de backend, versão do driver, falhas de chamada (função + código), import, troca de resolução.
- Erro de driver em runtime → banner com mensagem e código; não fecha o app.
- Panic no worker não pode travar a UI: worker reporta `WorkerDown`; UI mostra erro e oferece reiniciar o worker.

## 10. Testes

Unitários (`settcolor-core`):

- Match de perfil: path exato, fallback por nome, case-insensitive, ordem da lista, exclusão do próprio exe.
- Roundtrip de config JSON; migração de `version` desconhecida; config corrompida gera backup e defaults.
- Conversão de nível no import (NVIDIA e AMD, abaixo/acima do neutro, clamp).
- Parser do INI e do XML antigos com fixtures reais.
- Cálculo de percentual/posição de slider a partir de min/max/default.
- Resolução: escolha de modo válido e fallback quando o modo pedido não existe.
- Layout das structs NVAPI (`size_of`) e versão `size | 0x10000`.

Integração manual:

- AMD nesta máquina (RX 5700 XT): enumerar 2 displays, ler/escrever saturação, restaurar, hotkey, resolução, bandeja, autostart, import com config antiga de exemplo.
- NVIDIA: checklist em `docs/nvidia-test-checklist.md` (init, DVC, HUE, multi-monitor, laptop híbrido, erro de driver).
- Sem testes automatizados que dependam de GPU na v1.

## 11. Riscos e limitações

- **NVAPI sem hardware de teste aqui.** Backend isolado, status logado; validação depende de máquina NVIDIA.
- **IDs NVAPI são estáveis, mas não têm contrato público.** Documentar versão de driver testada no README.
- **Híbridos iGPU+dGPU**: um backend por execução; troca de GPU exige reiniciar (setting `gpu`).
- **HDR**: DVC/ADL podem se comportar diferente; fora de escopo tratar.
- **Resolução em fullscreen exclusivo**: o jogo pode trocar o modo depois do app; restauração ao sair continua funcionando.
- **tray-icon com eframe**: integração depende do loop do winit; se falhar, fallback é uma thread própria com `Shell_NotifyIcon`. Decidido na implementação, sem afetar o resto.
- **Brilho/contraste NVIDIA ausente** por limitação de API; não é bug.
- **Antivírus/anti-cheat**: hook de foreground e mudança de resolução são APIs legítimas, mas alguns anti-cheats podem reclamar; documentar.

## 12. Critérios de aceite (v1)

1. `cargo build --release` gera `settcolor.exe` 64-bit sem DLL extra no pacote.
2. Em AMD: alterar saturação pelo app muda a tela na hora; fechar o app restaura o Desktop.
3. Em NVIDIA: mesma coisa para saturação e matiz (validado pelo checklist em outra máquina).
4. Perfil por app aplica nível e resolução ao focar e restaura ao sair.
5. Boost OFF pelo hotkey volta ao Desktop; próximo foco em perfil reativa.
6. Config sobrevive a reinício; config corrompida não impede abrir.
7. Import da config antiga gera perfis equivalentes; valores só passam a valer depois de confirmar o import.
8. UI em PT-BR e EN conforme Windows, trocável sem reiniciar.
9. Autostart e bandeja funcionam sem admin.
10. Nenhum crash com GPU ausente/indisponível: UI abre com diagnóstico.

## 13. Decisões registradas

- **NVAPI direto em vez de `vibranceDLL.dll`**: remove binário fechado, permite 64-bit e uma base de código só.
- **Core separado da UI**: backend NVIDIA não é testável nesta máquina; a lógica precisa de testes sem GPU.
- **Valores nativos do driver**: evita ranges fixos errados (bug AMD 100–300).
- **Cores por display desde o início**: requisito do usuário; herança do Desktop reduz config duplicada.
- **Import proporcional preservando o neutro**: evita perfil importado saturar no máximo ao mudar de range.
- **Um backend por execução**: simplifica e cobre o caso real (um driver ativo por display).

## 14. Fora de escopo consciente

- Perfis por janela/título (só executável).
- Sincronizar config entre máquinas.
- Detecção de jogo por launcher/Steam.
- Efeitos de transição suave de cor.
- Suporte a Intel.
