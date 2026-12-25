// Only copied into the temporary test tree. Verify the production destination
// before diverting the socket. Never accept a real API key, proxy or remote host.
{
    if ![std::hint::black_box("local-fixture-not-a-key"), std::hint::black_box("second-fixture-not-a-key")].contains(&key)
        || host != wide("api.deepseek.com")
        || port != 443 || flags != WINHTTP_FLAG_SECURE
        || proxy != WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY || timeout != 25000 {
        return Err(1);
    }
    let port_file = std::env::current_exe().map_err(|_| 1)?.with_file_name("loopback.port");
    let local_port = std::fs::read_to_string(port_file).map_err(|_| 1)?
        .trim().parse::<u16>().map_err(|_| 1)?;
    if local_port < 1024 {
        return Err(1);
    }
    (wide("127.0.0.1"), local_port, 0, WINHTTP_ACCESS_TYPE_NO_PROXY, 1450)
}
