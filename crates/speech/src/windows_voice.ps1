$ErrorActionPreference = 'Stop'
$answers = New-Object IO.StreamWriter([Console]::OpenStandardOutput(), (New-Object Text.UTF8Encoding $false))
try {
    Add-Type -AssemblyName System.Speech
    $reader = New-Object IO.StreamReader([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)
    $request = $reader.ReadToEnd() | ConvertFrom-Json
    $speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
    if ($request.list) {
        foreach ($v in $speaker.GetInstalledVoices()) {
            if ($v.Enabled) {
                $i = $v.VoiceInfo
                $answers.WriteLine((@{ name = $i.Name; language = $i.Culture.Name; gender = "$($i.Gender)" } | ConvertTo-Json -Compress))
            }
        }
    } else {
        $speaker.SelectVoice($request.voice)
        $speaker.Rate = [int]$request.rate
        $speaker.SetOutputToWaveFile($request.out)
        $speaker.Speak([string]$request.text)
        $speaker.Dispose()
        $answers.WriteLine('{"done":true}')
    }
} catch {
    $answers.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress))
}
$answers.Flush()
