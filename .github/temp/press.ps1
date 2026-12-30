# Temporary: presses a named button in NeatCraft through Windows UI Automation.
param([int]$Id, [string]$Name)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [Windows.Automation.AutomationElement]
$byPid = New-Object Windows.Automation.PropertyCondition($A::ProcessIdProperty, $Id)
$byName = New-Object Windows.Automation.PropertyCondition($A::NameProperty, $Name)
for ($i = 0; $i -lt 40; $i++) {
  foreach ($w in $A::RootElement.FindAll('Children', $byPid)) {
    $b = $w.FindFirst('Descendants', $byName)
    if ($b) { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); "pressed $Name"; exit 0 }
  }
  Start-Sleep -Milliseconds 500
}
"not found: $Name"; foreach ($w in $A::RootElement.FindAll('Children', $byPid)) { "window: " + $w.Current.Name; $w.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) | Select-Object -First 60 | ForEach-Object { "  " + $_.Current.ControlType.ProgrammaticName + ": " + $_.Current.Name } }
exit 1
