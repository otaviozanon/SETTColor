# Checklist NVIDIA (NVAPI)

Rodar em máquina com GPU NVIDIA e `nvapi64.dll` presente.

## Auditoria sem hardware (já feita)

Conferido contra `nvapi.h`/`nvapi_interface.h` oficiais e o wrapper NvAPIWrapper:

- IDs de função batem: `Initialize`, `EnumNvidiaDisplayHandle`, `GetAssociatedNvidiaDisplayName`, `GetAssociatedDisplayOutputId`, `GetDVCInfoEx`, `SetDVCLevelEx`, `GetHUEInfo`, `SetHUEAngle`.
- `NV_DVC_INFO_EX`: versão 1, 20 bytes (version + current/min/max/default).
- `NV_HUE_INFO`: versão 1, 12 bytes (version + current/default).
- Códigos de status (-6, -7, -8) batem com o header.
- **Corrigido:** `NvDisplayHandle` é ponteiro opaco de 8 bytes (`NV_DECLARE_HANDLE`), não `int`. O backend usava `i32`, o que corrompia a pilha no enum e passava handle truncado nas chamadas.
- `NvAPI_GetAssociatedNvidiaDisplayName` retorna `\\.\DISPLAYn`, confirmado.

Ainda falta o teste em hardware real.

## Inicialização

- [ ] `settcolor.exe --diagnose` mostra `NVAPI: ok`
- [ ] Lista os displays com `\\.\DISPLAYn` corretos
- [ ] GPU desktop: não mostra erro de sistema desconhecido
- [ ] Laptop híbrido: ou funciona, ou mostra código de erro NVAPI real (sem crash)

## Saturação (DVC)

- [ ] Valor lido bate com o NVIDIA Control Panel
- [ ] Mudar o slider muda a tela na hora
- [ ] Botão "Padrão" volta ao valor do driver
- [ ] Fechar o app restaura o Desktop
- [ ] Perfil por app aplica ao focar e restaura ao sair

## Matiz (HUE)

- [ ] Slider aparece se o driver reportar suporte
- [ ] Mudança tem efeito visível
- [ ] Valores extremos são clampados

## Multi-monitor

- [ ] Cada display tem valores independentes
- [ ] "Só no monitor principal" afeta apenas o primário
- [ ] Perfil aplica no monitor da janela quando há troca de resolução

## Resolução

- [ ] Modo do perfil aplica no monitor correto
- [ ] Sair do perfil restaura o modo anterior
- [ ] "Nunca trocar resolução" ignora a troca sem afetar cores

## Estabilidade

- [ ] Alternar entre jogo e desktop 20x sem travar
- [ ] Hotkey `Ctrl+Alt+V` liga/desliga boost
- [ ] Log sem erros repetidos de NVAPI
- [ ] Driver anotado no relatório: `_____________`
