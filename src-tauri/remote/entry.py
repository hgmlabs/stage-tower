def dispatch(request):
    action = request['action']
    if action == 'browse':
        return browse(request['path'])
    if action == 'resolve':
        return resolve_root(request['path'])
    if action == 'branches':
        return refresh(checked_root(request['path']))
    if action == 'inspect':
        return inspect_branch(request['reference'], request['view'])
    if action == 'review':
        return preview(request['selection'])[0]
    if action == 'deploy':
        signal.signal(signal.SIGHUP, signal.SIG_IGN)
        return deploy(request['review'])
    if action == 'acknowledge':
        return acknowledge(request)
    if action == 'status':
        return status(request)
    raise Failure('Unsupported server operation.')


def main(raw=None):
    os.umask(0o077)
    try:
        if raw is None:
            raw = sys.stdin.buffer.read(4 * 1024 * 1024 + 1)
        require(0 < len(raw) <= 4 * 1024 * 1024, 'Invalid server request size.')
        send(dict(value=dispatch(json.loads(raw))))
    except Failure as error:
        send(dict(error=str(error)))
    except PermissionError:
        send(dict(error='Permission denied on the server. Check access to this folder.'))
    except UnicodeError:
        send(dict(error='A file name or Git reference cannot be displayed safely.'))
    except Exception:
        send(dict(error='The server could not complete this operation. Inspect the repository and run record.'))


if __name__ == '__main__':
    main()
