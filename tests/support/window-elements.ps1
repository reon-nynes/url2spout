param([int]$Window)
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
$root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Window)
$all=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
@($all | ForEach-Object {
    $n=$_.Current
    $r=$n.BoundingRectangle
    if($n.Name -and !$r.IsEmpty){
        @{name=$n.Name;type=$n.ControlType.ProgrammaticName;focused=$n.HasKeyboardFocus;x=$r.X;y=$r.Y;w=$r.Width;h=$r.Height}
    }
}) | ConvertTo-Json -Compress -AsArray
