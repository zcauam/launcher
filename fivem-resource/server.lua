local queueUrl = GetConvar('queue_api_url', 'http://127.0.0.1:3000')
local apiSecret = GetConvar('queue_api_secret', 'troque-este-segredo')

AddEventHandler('playerConnecting', function(_, _, deferrals)
    local player = source
    deferrals.defer()
    Wait(0)
    deferrals.update('Verificando sua autorização de acesso...')

    local license
    for _, identifier in ipairs(GetPlayerIdentifiers(player)) do
        if string.sub(identifier, 1, 8) == 'license:' then license = identifier break end
    end
    if not license then
        deferrals.done('Não foi possível identificar sua licença FiveM. Abra o servidor pelo launcher.')
        return
    end

    PerformHttpRequest(queueUrl .. '/api/authorize', function(status, body)
        if status == 200 then
            deferrals.done()
        elseif status == 403 then
            deferrals.done('Você não tem uma vaga ativa na fila. Entre pelo launcher e aguarde sua vez.')
        else
            deferrals.done('O serviço de fila está indisponível. Tente novamente em instantes.')
        end
    end, 'POST', json.encode({ license = license }), {
        ['Content-Type'] = 'application/json', ['x-api-secret'] = apiSecret
    })
end)
