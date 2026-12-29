// Qualification-only insertion after the original confirmed-exit refusal.
export const failureInsertion='            ObservePartialCopyFailure(processHandle);\n';
export const selftestInsertion='        if (args.Length == 1 && args[0] == "--qualification-selftest") return RunFailureObserverSelfTest();\n';
export function instrumentFailureOnly(source){
 const nl=source.includes('\r\n')?'\r\n':'\n';
 const catchBlock=['        catch (InvalidOperationException)','        {','            if (IsConfirmedExited(processHandle))','            {','                commandPartialCopyReceipt = null;','                return null;','            }','            throw;','        }'].join(nl);
 const main=['    public static int Main(string[] args)','    {'].join(nl)+nl;
 if(source.split(catchBlock).length!==2||source.split(main).length!==2)throw new Error('Unexpected native inspector boundaries');
 const changedCatch=catchBlock.replace('            throw;',failureInsertion.replaceAll('\n',nl)+'            throw;');
 return source.replace(catchBlock,changedCatch).replace(main,main+selftestInsertion.replaceAll('\n',nl));
}
