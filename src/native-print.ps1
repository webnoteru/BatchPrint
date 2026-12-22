# Windows PowerShell 5.1; Windows PDF and GDI+ printing, optional Office COM export.
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$mode=$env:BATCHPRINT_MODE
$source=$env:BATCHPRINT_SOURCE
$dest=$env:BATCHPRINT_DEST
$kind=$env:BATCHPRINT_KIND
Add-Type -AssemblyName System.Drawing
function Office-Id {
    switch ($kind) {'word' {'Word.Application'} 'excel' {'Excel.Application'} 'powerpoint' {'PowerPoint.Application'} default {''}}
}
function Has-Office {
    $id=Office-Id
    return ($id -ne '' -and $null -ne [type]::GetTypeFromProgID($id,$false))
}
function Export-Office {
    if (!(Has-Office)) {Write-Output 'UNAVAILABLE';return}
    $name=switch($kind){'word'{'WINWORD'} 'excel'{'EXCEL'} 'powerpoint'{'POWERPNT'}}
    if (Get-Process -Name $name -ErrorAction SilentlyContinue) {throw 'Close the corresponding Office application before batch export, to protect your open documents.'}
    $app=$null;$doc=$null;$security=$null;$alerts=$null;$events=$null;$links=$null
    try {
        $app=New-Object -ComObject (Office-Id)
        $security=$app.AutomationSecurity
        $app.AutomationSecurity=3
        $alerts=$app.DisplayAlerts
        if($kind -eq 'word'){
            $app.DisplayAlerts=0
            $links=$app.Options.UpdateLinksAtOpen
            $app.Options.UpdateLinksAtOpen=$false
            $doc=$app.Documents.Open($source,$false,$true,$false)
            $doc.ExportAsFixedFormat($dest,17,$false)
        }elseif($kind -eq 'excel'){
            $app.DisplayAlerts=$false
            $events=$app.EnableEvents;$app.EnableEvents=$false
            $doc=$app.Workbooks.Open($source,0,$true)
            $doc.ExportAsFixedFormat(0,$dest,0,$true,$false)
        }else{
            $app.DisplayAlerts=1
            $doc=$app.Presentations.Open($source,-1,0,0)
            $doc.SaveAs($dest,32)
        }
        if(!(Test-Path -LiteralPath $dest -PathType Leaf)){throw 'Office did not create PDF.'}
        Write-Output 'EXPORTED'
    }finally{
        if($null -ne $doc){
            try{if($kind -eq 'word'){$doc.Close(0)}elseif($kind -eq 'excel'){$doc.Close($false)}else{$doc.Saved=-1;$doc.Close()}}catch{}
            try{[void][Runtime.InteropServices.Marshal]::ReleaseComObject($doc)}catch{}
        }
        if($null -ne $app){
            try{if($null -ne $security){$app.AutomationSecurity=$security}}catch{}
            try{if($null -ne $alerts){$app.DisplayAlerts=$alerts}}catch{}
            try{if($null -ne $events){$app.EnableEvents=$events}}catch{}
            try{if($null -ne $links){$app.Options.UpdateLinksAtOpen=$links}}catch{}
            try{if($kind -eq 'word'){if($app.Documents.Count -eq 0){$app.Quit(0)}}elseif($kind -eq 'excel'){if($app.Workbooks.Count -eq 0){$app.Quit()}}else{if($app.Presentations.Count -eq 0){$app.Quit()}}}catch{}
            try{[void][Runtime.InteropServices.Marshal]::ReleaseComObject($app)}catch{}
        }
    }
}
function Initialize-Pdf {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $script:storageType=[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
    $script:pdfType=[Windows.Data.Pdf.PdfDocument,Windows.Data.Pdf,ContentType=WindowsRuntime]
    $script:streamType=[Windows.Storage.Streams.InMemoryRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
    $script:optionsType=[Windows.Data.Pdf.PdfPageRenderOptions,Windows.Data.Pdf,ContentType=WindowsRuntime]
    $script:readerType=[Windows.Storage.Streams.DataReader,Windows.Storage.Streams,ContentType=WindowsRuntime]
    $methods=[System.WindowsRuntimeSystemExtensions].GetMethods()
    $script:asResult=$methods|Where-Object{$_.Name -eq 'AsTask' -and $_.IsGenericMethodDefinition -and $_.GetGenericArguments().Length -eq 1 -and $_.GetParameters().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name.StartsWith('IAsyncOperation') -and !$_.GetParameters()[0].ParameterType.Name.Contains('Progress')}|Select-Object -First 1
    $script:asAction=$methods|Where-Object{$_.Name -eq 'AsTask' -and !$_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'}|Select-Object -First 1
    if(!$script:asResult -or !$script:asAction){throw 'Windows PDF API unavailable.'}
}
function Wait-Result($op,[type]$t){
    $task=$script:asResult.MakeGenericMethod($t).Invoke($null,@($op))
    $task.Wait()
    return $task.Result
}
function Wait-Action($op){
    $task=$script:asAction.Invoke($null,@($op))
    $task.Wait()
}
function Open-Pdf {
    Initialize-Pdf
    $t=$script:storageType
    $file=Wait-Result ($t::GetFileFromPathAsync($source)) $t
    $t=$script:pdfType
    $script:pdf=Wait-Result ($t::LoadFromFileAsync($file)) $t
    $script:count=[int]$script:pdf.PageCount
    if($script:count -lt 1){throw 'Empty PDF.'}
}
function Get-PdfBitmap([int]$index){
    $page=$script:pdf.GetPage([uint32]$index)
    $stream=$null;$reader=$null;$memory=$null;$image=$null
    try{
        $t=$script:streamType;$stream=$t::new()
        $t=$script:optionsType;$opt=$t::new()
        $w=[double]$page.Size.Width;$h=[double]$page.Size.Height
        if($w -le 0 -or $h -le 0){throw 'Invalid page size.'}
        $scale=[Math]::Min(300.0/96.0,4096.0/[Math]::Max($w,$h))
        $opt.DestinationWidth=[uint32][Math]::Max(1,[Math]::Round($w*$scale))
        $opt.DestinationHeight=[uint32][Math]::Max(1,[Math]::Round($h*$scale))
        Wait-Action ($page.RenderToStreamAsync($stream,$opt))
        if($stream.Size -le 0 -or $stream.Size -gt 134217728){throw 'Invalid PDF raster size.'}
        $t=$script:readerType;$reader=$t::new($stream.GetInputStreamAt(0))
        $loaded=Wait-Result ($reader.LoadAsync([uint32]$stream.Size)) ([uint32])
        if($loaded -ne $stream.Size){throw 'Incomplete PDF rendering.'}
        $bytes=[byte[]]::new([int]$loaded);$reader.ReadBytes($bytes)
        $memory=[IO.MemoryStream]::new($bytes)
        $image=[Drawing.Image]::FromStream($memory,$true,$true)
        return [Drawing.Bitmap]::new($image)
    }finally{
        if($image){$image.Dispose()};if($memory){$memory.Dispose()}
        if($reader){$reader.Dispose()};if($stream){$stream.Dispose()};$page.Dispose()
    }
}
function Open-Input {
    $script:count=1;$script:index=0;$script:offset=0
    $script:img=$null;$script:font=$null;$script:fmt=$null;$script:pdf=$null;$script:dimension=$null
    if($kind -eq 'pdf'){Open-Pdf}
    elseif($kind -eq 'image'){
        $script:img=[Drawing.Image]::FromFile($source)
        if($script:img.FrameDimensionsList -contains [Drawing.Imaging.FrameDimension]::Page.Guid){
            $script:dimension=[Drawing.Imaging.FrameDimension]::Page
            $script:count=$script:img.GetFrameCount($script:dimension)
        }
    }elseif($kind -eq 'text'){
        try{$script:body=[IO.File]::ReadAllText($source,[Text.UTF8Encoding]::new($false,$true))}
        catch [Text.DecoderFallbackException]{$script:body=[IO.File]::ReadAllText($source,[Text.Encoding]::Default)}
        if($script:body.Length -eq 0){throw 'Empty text file.'}
        $script:font=[Drawing.Font]::new('Segoe UI',11)
        $script:fmt=[Drawing.StringFormat]::new()
        $script:fmt.FormatFlags=[Drawing.StringFormatFlags]::LineLimit
    }else{throw 'Unsupported native format.'}
}
function Draw-Fit($g,$img,[Drawing.RectangleF]$bounds){
    $scale=[Math]::Min($bounds.Width/$img.Width,$bounds.Height/$img.Height)
    $w=[single]($img.Width*$scale);$h=[single]($img.Height*$scale)
    $r=[Drawing.RectangleF]::new($bounds.X+($bounds.Width-$w)/2,$bounds.Y+($bounds.Height-$h)/2,$w,$h)
    $g.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.DrawImage($img,$r)
}
function Draw-Next($g,[Drawing.RectangleF]$bounds){
    if($bounds.Width -le 0 -or $bounds.Height -le 0){throw 'Invalid printable area.'}
    if($kind -eq 'text'){
        $remaining=$script:body.Substring($script:offset)
        $chars=0;$lines=0
        [void]$g.MeasureString($remaining,$script:font,$bounds.Size,$script:fmt,[ref]$chars,[ref]$lines)
        if($chars -lt 1){throw 'Page too small for text.'}
        $g.DrawString($remaining.Substring(0,$chars),$script:font,[Drawing.Brushes]::Black,$bounds,$script:fmt)
        $script:offset+=$chars
        return ($script:offset -lt $script:body.Length)
    }
    if($kind -eq 'pdf'){
        $bitmap=Get-PdfBitmap $script:index
        try{Draw-Fit $g $bitmap $bounds}finally{$bitmap.Dispose()}
    }else{
        if($script:dimension){[void]$script:img.SelectActiveFrame($script:dimension,$script:index)}
        Draw-Fit $g $script:img $bounds
    }
    $script:index++
    return ($script:index -lt $script:count)
}
function Close-Input {
    if($script:img){$script:img.Dispose()};if($script:font){$script:font.Dispose()};if($script:fmt){$script:fmt.Dispose()}
}
try{
    if($mode -eq 'detect'){if(Has-Office){'AVAILABLE'}else{'UNAVAILABLE'}}
    elseif($mode -eq 'export'){Export-Office}
    elseif($mode -eq 'render-test' -or $mode -eq 'print'){
        try{
            Open-Input
            if($mode -eq 'render-test'){
                $n=0
                do{
                    $bitmap=[Drawing.Bitmap]::new(800,1100)
                    $g=[Drawing.Graphics]::FromImage($bitmap)
                    try{$g.PageUnit=[Drawing.GraphicsUnit]::Pixel;$g.Clear([Drawing.Color]::White);$more=Draw-Next $g ([Drawing.RectangleF]::new(30,30,740,1040));$n++}finally{$g.Dispose();$bitmap.Dispose()}
                    if($n -gt 1000){throw 'Render test exceeded page limit.'}
                }while($more)
                Write-Output "RENDERED $n"
            }else{
                $printer=$env:BATCHPRINT_PRINTER
                $copies=[int]$env:BATCHPRINT_COPIES
                if($copies -lt 1 -or $copies -gt 99){throw 'Invalid copies.'}
                $doc=[Drawing.Printing.PrintDocument]::new()
                try{
                    $doc.PrinterSettings.PrinterName=$printer
                    if(!$doc.PrinterSettings.IsValid){throw 'Selected printer is unavailable.'}
                    $doc.PrintController=[Drawing.Printing.StandardPrintController]::new()
                    $doc.DocumentName=[IO.Path]::GetFileName($source)
                    $doc.DefaultPageSettings.Margins=[Drawing.Printing.Margins]::new(25,25,25,25)
                    $script:failure=$null
                    $doc.add_PrintPage({
                        param($sender,$e)
                        try{
                            $p=$e.PageSettings.PrintableArea
                            $m=$e.MarginBounds
                            $r=[Drawing.RectangleF]::Intersect($p,[Drawing.RectangleF]::new($m.X,$m.Y,$m.Width,$m.Height))
                            $r.Offset(-$e.PageSettings.HardMarginX,-$e.PageSettings.HardMarginY)
                            $e.HasMorePages=Draw-Next $e.Graphics $r
                        }catch{$script:failure=$_.ToString();$e.Cancel=$true;$e.HasMorePages=$false}
                    })
                    # Submit complete copies in sequence, independent of printer driver copy limit.
                    for($i=0;$i -lt $copies;$i++){
                        $script:index=0;$script:offset=0
                        $doc.Print()
                        if($script:failure){throw $script:failure}
                    }
                    Write-Output 'SUBMITTED'
                }finally{$doc.Dispose()}
            }
        }finally{Close-Input}
    }else{throw 'Unknown BatchPrint mode.'}
}catch{[Console]::Error.WriteLine($_.ToString());exit 1}
