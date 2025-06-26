#!/usr/bin/python3

import gdb
import os
import zlib
import optparse
import shlex
import pefile
import sys
from ctypes import sizeof

sys.path.append(os.path.dirname(os.path.abspath(__file__)))
sys.path.append(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'edk2', 'BaseTools', 'Scripts'))

from efi_debugging import patch_ctypes

if __name__ == "__main__":
    # Get python backtraces to debug errors in this script
    gdb.execute("set python print-stack full")

    # tell efi_debugging how to walk data structures with pointers
    try:
        pointer_width = gdb.lookup_type('int').pointer().sizeof
    except ValueError:
        pointer_width = 8
    try:
        if (not hasattr(EFI_SYSTEM_TABLE, '_fields_')):
            patch_ctypes(pointer_width)
    except NameError:
        patch_ctypes(pointer_width)
        pass

from efi_debugging import EfiConfigurationTable
from efi_debugging import EfiDevicePath
from efi_debugging import EFI_SYSTEM_TABLE, EFI_SYSTEM_TABLE_POINTER
from efi_debugging import EFI_DEBUG_IMAGE_INFO_TABLE_HEADER
from efi_debugging import EFI_DEBUG_IMAGE_INFO_NORMAL
from efi_debugging import EFI_LOADED_IMAGE_PROTOCOL
from efi_debugging import EFI_DEBUG_IMAGE_INFO
from efi_debugging import PeTeImage

class EfiCmd (gdb.Command):
    """Commands for debugging EFI. efi <cmd>"""

    def __init__(self):
        super(EfiCmd, self).__init__("efi",
                                     gdb.COMMAND_NONE,
                                     gdb.COMPLETE_NONE,
                                     True)

    def invoke(self, arg, from_tty):
        '''default to loading symbols'''
        if '-h' in arg or '--help' in arg:
            gdb.execute('help efi')
        else:
            # default to loading all symbols
            #gdb.execute('efi symbols --extended')
            pass

class EfiShowVendorCmd (gdb.Command):
    """Show EFI Vendor."""

    def __init__(self):
        super(EfiShowVendorCmd, self).__init__(
            "efi showvendor", gdb.COMMAND_NONE)

        self.file = GdbFileObject()

    def create_options(self, arg, from_tty):
        usage = "usage: %prog [option] [arg]"
        description = (
            "Command for test" )

        self.parser = optparse.OptionParser(
            description = description,
            prog = "efi showvendor",
            usage = usage,
            add_help_option = False)

        return self.parser.parse_args(shlex.split(arg))

    def get_system_table_pointer(self):
        start_addr = 0x0
        end_addr = 0xf0000000
        alignment = 0x00400000
        pattern_guid = 0x5453595320494249

        current_addr = start_addr
        system_table_pointer = None
        system_table_pointer_addr = None
        crc32_func = zlib.crc32
        while (current_addr < end_addr):
            try:
                self.file.seek(current_addr)
                a = self.file.read(sizeof(EFI_SYSTEM_TABLE_POINTER))
            except:
                current_addr = current_addr + alignment
                continue
            system_table_pointer = EFI_SYSTEM_TABLE_POINTER.from_buffer(bytearray(a))
            if (system_table_pointer.Signature == pattern_guid):
                t1 = bytearray(system_table_pointer)[:16]
                crc32_value = crc32_func(t1)
                crc32_value = crc32_func(b'\0\0\0\0\0\0\0\0', crc32_value)
                if (crc32_value == system_table_pointer.Crc32):
                    system_table_pointer_addr = current_addr
                    break
            current_addr = current_addr + alignment
            system_table_pointer = None
        return system_table_pointer

    def get_system_table(self):
        system_table_pointer = self.get_system_table_pointer()
        system_table = None
        system_table_addr = None
        if (system_table_pointer != None):
            system_table_addr = system_table_pointer.EfiSystemTableBase
            data = gdb.selected_inferior().read_memory(system_table_addr, sizeof(EFI_SYSTEM_TABLE))
            system_table = EFI_SYSTEM_TABLE.from_buffer(bytearray(data))
            
            guid1 = system_table_pointer.Signature
            guid2 = gdb.selected_inferior().read_memory(system_table_addr, 8)
            if (system_table_pointer.Signature != system_table.Hdr.Signature):
                system_table = None
        return system_table

    def get_system_table_vendor_str(self, system_table):
        vendor_str = ""
        while (True):
            addr1 = system_table.FirmwareVendor+len(vendor_str)*2
            data1 = gdb.selected_inferior().read_memory(addr1, 2)
            vendor_str_b = bytearray(data1)
            if (vendor_str_b == [b'\0', b'\0']):
                break
            s1 = None
            try:
                s1 = vendor_str_b.decode('utf-16')
            except:
                break
            if (s1 == "\0"):
                break
            vendor_str = vendor_str + s1
        return vendor_str

    def invoke(self, arg, from_tty):
        system_table = self.get_system_table()
        vendor_str = self.get_system_table_vendor_str(system_table)
        print("Firmware Vendor: " + vendor_str)
        print("Firmware Version: %d"%(system_table.FirmwareRevision))

class GdbFileObject(object):
    '''Provide a file like object required by efi_debugging'''

    def __init__(self):
        self.inferior = gdb.selected_inferior()
        self.offset = 0

    def tell(self):
        return self.offset

    def read(self, size=-1):
        if size == -1:
            # arbitrary default size
            size = 0x1000000

        try:
            data = self.inferior.read_memory(self.offset, size)
        except MemoryError:
            data = bytearray(size)
            assert False
        if len(data) != size:
            raise MemoryError(
                f'gdb could not read memory 0x{size:x}'
                + f' bytes from 0x{self.offset:08x}')
        else:
            # convert memoryview object to a bytestring.
            return data.tobytes()

    def readable(self):
        return True

    def seek(self, offset, whence=0):
        if whence == 0:
            self.offset = offset
        elif whence == 1:
            self.offset += offset
        else:
            # whence == 2 is seek from end
            raise NotImplementedError

    def seekable(self):
        return True

    def write(self, data):
        self.inferior.write_memory(self.offset, data)
        return len(data)

    def writable(self):
        return True

    def truncate(self, size=None):
        raise NotImplementedError

    def flush(self):
        raise NotImplementedError

    def fileno(self):
        raise NotImplementedError

class EfiTablesCmd (gdb.Command):
    """Dump EFI System Tables. Type 'table -h' for more info."""

    def __init__(self):
        super(EfiTablesCmd, self).__init__("efi table", gdb.COMMAND_NONE)

        self.file = GdbFileObject()

    def create_options(self, arg, from_tty):
        usage = "usage: %prog [options] [arg]"
        description = "Dump EFI System Tables. Requires symbols to be loaded"

        self.parser = optparse.OptionParser(
            description=description,
            prog='efi table',
            usage=usage,
            add_help_option=False)

        self.parser.add_option(
            '-h',
            '--help',
            action='store_true',
            dest='help',
            help='Show help for the command',
            default=False)

        return self.parser.parse_args(shlex.split(arg))

    def invoke(self, arg, from_tty):
        '''gdb command to dump EFI System Tables'''

        try:
            (options, _) = self.create_options(arg, from_tty)
            if options.help:
                self.parser.print_help()
                return
        except ValueError:
            print('bad arguments!')
            return

        gST = efishowvendorcmd.get_system_table_pointer()
        if gST is None:
            print('Error: This command requires symbols for gST to be loaded')
            return

        table = EfiConfigurationTable(
            self.file)
        if table:
            print(table, '\n')

class EfiLoadSymbolsCmd (gdb.Command):
    """Load Debug symbols. Type 'loadsymbols -h' for more info."""

    def __init__(self):
        super(EfiLoadSymbolsCmd, self).__init__("efi loadsymbols", gdb.COMMAND_NONE)

        self.file = GdbFileObject()

    def _ctype_read(self, ctype_struct, offset=0):
        '''ctype worker function to read data'''
        if offset != 0:
            self.file.seek(offset)

        data = self.file.read(sizeof(ctype_struct))
        return ctype_struct.from_buffer(bytearray(data))

    def parse_guid_file(self, filepath):
        result_dict = {}
        try:
            with open(filepath, 'r', encoding='utf-8') as f:
                for line_num, line in enumerate(f, 1):
                    stripped_line = line.strip()

                    # Bypass empty line
                    if not stripped_line:
                        continue

                    parts = stripped_line.split(' ', 1)

                    if len(parts) == 2:
                        key = parts[0].upper()
                        value = parts[1]
                        result_dict[key] = value
        except FileNotFoundError:
            print(f"Error: no such file '{filepath}'")
            return None
        except Exception as e:
            print(f"Error: {e}")
            return None

        return result_dict

    def create_options(self, arg, from_tty):
        usage = "usage: %prog [options] [arg]"
        description = "Load debug symbols"

        self.parser = optparse.OptionParser(
            description=description,
            prog='efi loadsymbols',
            usage=usage,
            add_help_option=False)

        self.parser.add_option(
            '-h',
            '--help',
            action='store_true',
            dest='help',
            help='Show help for the command',
            default=False)

        self.parser.add_option(
            '-g',
            '--guidfile',
            dest='guidfile',
            help='guid file generate by EDK2',
            metavar="FILE")

        self.parser.add_option(
            '-m',
            '--matchname',
            dest='matchname',
            help='name for matching',
            metavar="NAME")

        return self.parser.parse_args(shlex.split(arg))

    def invoke(self, arg, from_tty):
        '''gdb command to dump EFI System Tables'''

        try:
            (options, args) = self.create_options(arg, from_tty)
            if options.help:
                self.parser.print_help()
                return
        except ValueError:
            print('bad arguments!')
            return

        # Load GUID map. This file is generated by edk2. Usually called Guid.xref.
        guidmap = {}
        
        if (options.guidfile):
            guidmap = self.parse_guid_file(options.guidfile)

        table = EfiConfigurationTable(
            self.file)
        if (len(args) >= 2):
            peFilename = args[0]
            debugFilename = args[1]
            if table:
                configTable1 = table.GetConfigTable('49152e77-1ada-4764-b7a2-7afefed95e8b')
                debugImageInfoTableHeader = self._ctype_read(EFI_DEBUG_IMAGE_INFO_TABLE_HEADER, configTable1)
                normalImageArray = EFI_DEBUG_IMAGE_INFO * debugImageInfoTableHeader.TableSize
                normalImageArray = self._ctype_read(normalImageArray, debugImageInfoTableHeader.EfiDebugImageInfoTable)

                for i in range(debugImageInfoTableHeader.TableSize):
                    ImageInfo = self._ctype_read(EFI_DEBUG_IMAGE_INFO_NORMAL, normalImageArray[i].NormalImage)
                    loadedImage = self._ctype_read(
                        EFI_LOADED_IMAGE_PROTOCOL,
                        ImageInfo.LoadedImageProtocolInstance)
                    devicepath1 = EfiDevicePath(self.file).device_path_node(loadedImage.FilePath)
                    (hdr1, cnode1, filepath1) = devicepath1
                    # In U-boot or those EFI apps loaded by Shell.efi, the extra field
                    # contains the filename of the loaded efi.
                    if (filepath1):
                        filepath1 = filepath1.decode("utf-16").rstrip('\x00')
                    else:
                        filepath1 = None
                    # Strip the path. We only need the basename
                    if (filepath1):
                        filepath1 = filepath1.replace('\\', os.sep)
                        filepath1 = os.path.basename(filepath1)

                    # In EDK2, the built-in apps has a GUID assigned.
                    fvfilename = None
                    if (cnode1 and hdr1.Type == 0x04 and hdr1.SubType == 0x06):
                        fvfilename = "%08X-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X"%(cnode1.FvFileName.Data1,cnode1.FvFileName.Data2,cnode1.FvFileName.Data3,cnode1.FvFileName.Data4[0],cnode1.FvFileName.Data4[1],cnode1.FvFileName.Data4[2],cnode1.FvFileName.Data4[3],cnode1.FvFileName.Data4[4],cnode1.FvFileName.Data4[5],cnode1.FvFileName.Data4[6],cnode1.FvFileName.Data4[7])

                    filepath2 = None
                    if (options.matchname):
                        filepath2 = options.matchname

                    loadAddress = loadedImage.ImageBase
                    loadSize = loadedImage.ImageSize
                    if ((filepath1 and filepath1 == os.path.basename(peFilename)) or (filepath1 and filepath2 and filepath1 == filepath2) or (fvfilename and fvfilename in guidmap and guidmap[fvfilename] == os.path.splitext(os.path.basename(peFilename))[0])):
                        pe = pefile.PE(peFilename)
                        sections_data = {}
                        for section in pe.sections:
                            name = section.Name.decode('utf-8').rstrip('\x00')
                            sections_data[name] = section
                        pe.close()
                        textAddress = sections_data['.text'].VirtualAddress
                        dataAddress = None
                        if ('.data' in sections_data):
                            dataAddress = sections_data['.data'].VirtualAddress
                        rdataAddress = None
                        if ('.rdata' in sections_data):
                            rdataAddress = sections_data['.rdata'].VirtualAddress
                        print ("LoadedImage address: 0x%x, size: 0x%x"%(loadAddress, loadSize))
                        print ("PE text offset: 0x%x"%(textAddress))
                        gdbcmd1 = 'add-symbol-file ' + debugFilename + \
                                  ' ' + hex(loadAddress + textAddress)
                        if (dataAddress):
                            print ("PE data offset: 0x%x"%(dataAddress))
                            gdbcmd1 = gdbcmd1 + \
                                      ' -s .data ' + hex(loadAddress + dataAddress)
                        if (rdataAddress):
                            print ("PE rdata offset: 0x%x"%(rdataAddress))
                            gdbcmd1 = gdbcmd1 + \
                                      ' -s .rdata ' + hex(loadAddress + rdataAddress)
                        gdb.execute(gdbcmd1,
                              False, True)


class EfiTestCmd (gdb.Command):
    """Test command."""

    def __init__(self):
        super(EfiTestCmd, self).__init__("efi test", gdb.COMMAND_NONE)

        self.file = GdbFileObject()

    def _ctype_read(self, ctype_struct, offset=0):
        '''ctype worker function to read data'''
        if offset != 0:
            self.file.seek(offset)

        data = self.file.read(sizeof(ctype_struct))
        return ctype_struct.from_buffer(bytearray(data))

    def create_options(self, arg, from_tty):
        usage = "usage: %prog [options] [arg]"
        description = "test"

        self.parser = optparse.OptionParser(
            description=description,
            prog='efi test',
            usage=usage,
            add_help_option=False)

        self.parser.add_option(
            '-h',
            '--help',
            action='store_true',
            dest='help',
            help='Show help for the command',
            default=False)

        return self.parser.parse_args(shlex.split(arg))

    def invoke(self, arg, from_tty):
        '''gdb command to dump EFI System Tables'''

        try:
            (options, args) = self.create_options(arg, from_tty)
            if options.help:
                self.parser.print_help()
                return
        except ValueError:
            print('bad arguments!')
            return

        table = EfiConfigurationTable(
            self.file)
        if (len(args) >= 1 and args[0] == "debuginfo"):
            if table:
                debugInfo = table.DebugImageInfo()
                for (addr1, size1) in debugInfo:
                    print("Address: 0x%x, Size: 0x%x"%(addr1, size1))
        if (len(args) >= 1 and args[0] == "list"):
            if table:
                configTable1 = table.GetConfigTable('49152e77-1ada-4764-b7a2-7afefed95e8b')
                debugImageInfoTableHeader = self._ctype_read(EFI_DEBUG_IMAGE_INFO_TABLE_HEADER, configTable1)
                normalImageArray = EFI_DEBUG_IMAGE_INFO * debugImageInfoTableHeader.TableSize
                normalImageArray = self._ctype_read(normalImageArray, debugImageInfoTableHeader.EfiDebugImageInfoTable)

                for i in range(debugImageInfoTableHeader.TableSize):
                    ImageInfo = self._ctype_read(EFI_DEBUG_IMAGE_INFO_NORMAL, normalImageArray[i].NormalImage)
                    loadedImage = self._ctype_read(
                        EFI_LOADED_IMAGE_PROTOCOL,
                        ImageInfo.LoadedImageProtocolInstance)
                    #filepath1 = '0x%x'%(loadedImage.FilePath)
                    #filepath1 = EfiDevicePath(self.file).device_path_node_str(loadedImage.FilePath, True)
                    filepath1 = EfiDevicePath(self.file, loadedImage.FilePath, False)
                    devicepath1 = EfiDevicePath(self.file).device_path_node(loadedImage.FilePath)
                    (hdr1, cnode1, filepath2) = devicepath1
                    fvfilename = "None"
                    if (cnode1 and hdr1.Type == 0x04 and hdr1.SubType == 0x06):
                        fvfilename = "%08X-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X"%(cnode1.FvFileName.Data1,cnode1.FvFileName.Data2,cnode1.FvFileName.Data3,cnode1.FvFileName.Data4[0],cnode1.FvFileName.Data4[1],cnode1.FvFileName.Data4[2],cnode1.FvFileName.Data4[3],cnode1.FvFileName.Data4[4],cnode1.FvFileName.Data4[5],cnode1.FvFileName.Data4[6],cnode1.FvFileName.Data4[7])

                    if (filepath2):
                        filepath2 = filepath2.decode("utf-16").rstrip('\x00')
                    else:
                        filepath2 = "None"
                    print ("%s: addr: 0x%x, size: 0x%x, path:%s"%(filepath2, loadedImage.ImageBase, loadedImage.ImageSize, fvfilename)) 
                    #print ("%s: addr: 0x%x, size: 0x%x, path:%s"%(filepath2, loadedImage.ImageBase, loadedImage.ImageSize, filepath1)) 

if __name__ == "__main__":
    EfiCmd()
    efishowvendorcmd = EfiShowVendorCmd()
    EfiTablesCmd()
    EfiLoadSymbolsCmd()
    EfiTestCmd()
