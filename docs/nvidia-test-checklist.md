# Checklist NVIDIA (NVAPI)

Rodar em máquina com GPU NVIDIA e `nvapi64.dll` presente.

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
