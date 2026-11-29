param([Parameter(Mandatory)][string]$Helper)
$ErrorActionPreference = 'Stop'
$helperPath = (Resolve-Path -LiteralPath $Helper).Path
$smokeRoot = Join-Path ([IO.Path]::GetTempPath()) ('zjsb-cli-smoke-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $smokeRoot | Out-Null
try {
    $smokeHelper = Join-Path $smokeRoot 'zjsb-helper.exe'
    Copy-Item -LiteralPath $helperPath -Destination $smokeHelper
    $claudeHome = Join-Path $smokeRoot 'claude'
    $codexHome = Join-Path $smokeRoot 'codex'
    New-Item -ItemType Directory -Path $claudeHome, $codexHome | Out-Null
    $initial = '{"theme":"keep-me","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"user-command"}]}]}}'
    [IO.File]::WriteAllText((Join-Path $claudeHome 'settings.json'), $initial)
    [IO.File]::WriteAllText((Join-Path $codexHome 'hooks.json'), $initial)

    function Invoke-SmokeHelper([string[]]$Arguments) {
        $info = [Diagnostics.ProcessStartInfo]::new($smokeHelper)
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $info.Environment['CODEX_HOME'] = $codexHome
        $info.Environment['CLAUDE_CONFIG_DIR'] = $claudeHome
        foreach ($arg in $Arguments) { $info.ArgumentList.Add($arg) }
        $proc = [Diagnostics.Process]::Start($info)
        $output = $proc.StandardOutput.ReadToEnd()
        $failure = $proc.StandardError.ReadToEnd()
        $proc.WaitForExit()
        if ($proc.ExitCode -ne 0) { throw $failure }
        if (-not $output.Trim()) { return $null }
        return ($output | ConvertFrom-Json)
    }

    foreach ($agent in @('claude', 'codex')) {
        $config = if ($agent -eq 'claude') { Join-Path $claudeHome 'settings.json' } else { Join-Path $codexHome 'hooks.json' }
        $result = Invoke-SmokeHelper @('tracking', 'install', $agent)
        $state = $result.agents | Where-Object kind -eq $agent
        if (-not $state.configured) { throw "$agent was not configured" }
        $installed = [IO.File]::ReadAllText($config)
        $null = Invoke-SmokeHelper @('tracking', 'repair', $agent)
        if ([IO.File]::ReadAllText($config) -ne $installed) { throw 'Repair duplicated or changed an unchanged installation' }
        $result = Invoke-SmokeHelper @('tracking', 'uninstall', $agent)
        if (($result.agents | Where-Object kind -eq $agent).configured) { throw "$agent was not removed" }
        $restored = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
        if ($restored.theme -ne 'keep-me' -or $restored.hooks.SessionStart[0].hooks[0].command -ne 'user-command') {
            throw 'User settings/hooks were not preserved'
        }
        if ($restored.hooks.SessionStart.Count -ne 1) { throw 'Owned hooks remained after uninstall' }
    }
    # No-hook fallback: a live Node-hosted agent's native Claude record changes
    # directories while its process argv stays exactly the same.
    $nodePath = (Get-Command node -ErrorAction Stop).Source
    $nodeInfo = [Diagnostics.ProcessStartInfo]::new($nodePath)
    $nodeInfo.UseShellExecute = $false
    $nodeInfo.CreateNoWindow = $true
    $nodeInfo.ArgumentList.Add('-e')
    $nodeInfo.ArgumentList.Add('setInterval(() => {}, 1000)')
    $nativeAgent = [Diagnostics.Process]::Start($nodeInfo)
    try {
        $sessions = Join-Path $claudeHome 'sessions'
        New-Item -ItemType Directory -Path $sessions | Out-Null
        $record = Join-Path $sessions ($nativeAgent.Id.ToString() + '.json')
        foreach ($dir in @('/project-a', '/project-b', '/project-a')) {
            [IO.File]::WriteAllText($record, (@{ sessionId = 'native-session'; cwd = $dir } | ConvertTo-Json -Compress))
            $result = Invoke-SmokeHelper @('running', $PID.ToString())
            if ($result.cwd -ne $dir -or $result.source -ne 'native') { throw 'Native no-hook directory tracking failed' }
        }
    }
    finally {
        $nativeAgent.Kill()
        $nativeAgent.WaitForExit()
        $nativeAgent.Dispose()
    }
    $result = Invoke-SmokeHelper @('running', $PID.ToString())
    if ($null -ne $result) { throw 'Dead native agent remained discoverable' }
    Write-Output 'PASS: isolated CLI install/repair/status/uninstall and no-hook native directory switching/exit'
}
finally {
    # This GUID-named directory is the only cleanup target.
    $resolvedSmokeRoot = [IO.Path]::GetFullPath($smokeRoot)
    $resolvedTemp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    if (-not $resolvedSmokeRoot.StartsWith($resolvedTemp, [StringComparison]::OrdinalIgnoreCase) -or
        -not ([IO.Path]::GetFileName($resolvedSmokeRoot)).StartsWith('zjsb-cli-smoke-')) {
        throw 'Unexpected smoke-test cleanup path'
    }
    Remove-Item -LiteralPath $resolvedSmokeRoot -Recurse -Force
}
