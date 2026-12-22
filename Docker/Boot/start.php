<?php
$url = '/Application/Boot/Boot';
if(file_exists($url)){
    $read = file($url);
    foreach($read as $line){
        $command = trim($line);
        if(substr($command, 0, 1) === '#'){
            continue;
        }
        if(!empty($command)){
            $explode = explode('#', $command, 2);
            exec($explode[0]);
            logger($command . PHP_EOL);
        }
    }
}

function logger($message){
    $log_dir = '/mnt/Vps4/Mount/Log/';
    $mkdir = @mkdir($log_dir, 0744, true);
    $log_file = 'boot.log';
    $log_url = $log_dir . $log_file;
    $data = (string) $message;
    $resource = @fopen($log_url, 'a');
    if($resource === false){
        return $resource;
    }
    flock($resource, LOCK_EX);
    for ($written = 0; $written < strlen($data); $written += $fwrite) {
        $fwrite = fwrite($resource, substr($data, $written));
        // 0 bytes written (disk full) would never advance $written: stop instead of looping forever
        if ($fwrite === false || $fwrite === 0) {
            break;
        }
    }
    flock($resource, LOCK_UN);
    fclose($resource);
}

/**
 * A zombie is a process that has exited but whose parent has not collected its exit status. Signals cannot remove
 * it (it is already dead, so `kill -9` does nothing): only its parent can, by waiting on it. Orphans are re-parented
 * to PID 1, which is this script, so it reaps them here.
 */
function kill_zombies(){
    if(function_exists('pcntl_waitpid')){
        $status = 0;
        // WNOHANG: collect every child that has already exited, without blocking on the ones still running
        while(($pid = pcntl_waitpid(-1, $status, WNOHANG)) > 0){
            logger('reaped zombie ' . $pid . PHP_EOL);
        }
        return;
    }
    // without pcntl this process cannot reap: at least report the zombies (STAT starts with Z: Z, Z+, Zs, ...)
    $output = shell_exec('ps -eo pid=,stat=');
    if(!is_string($output)){
        return;
    }
    foreach(explode("\n", $output) as $line){
        $line = preg_split('/\s+/', trim($line));
        if(count($line) >= 2 && strtoupper(substr($line[1], 0, 1)) === 'Z'){
            logger('zombie ' . $line[0] . ' (install php pcntl so init can reap it)' . PHP_EOL);
        }
    }
}

//keep init process running with pid 1
while(true){
    kill_zombies();
    sleep((60 * 1));
}