@project @persistence @bundle
Feature: Legacy Project Migration, Plain JSON Tool Library Import, and Portable Bundle Security
  As a CNC Machinist
  I want authentic legacy project files to upgrade losslessly, plain JSON tool libraries with holder geometry to import with full dimensions, and tampered or unsafe portable project bundles to be rejected unless explicitly permitted
  So that historical shop projects and shared archives remain safe to open

  Scenario: Opening authentic legacy project versions upgrades setups, operations, and tools losslessly
    Given authentic legacy project files across schema v1 and v2
    When I open the authentic legacy project files
    Then every authentic legacy project version upgrades losslessly with all setups, operations, and tools intact

  Scenario: Importing a plain JSON Fusion 360 tool library preserves cutter dimensions, presets, and holder geometry
    Given a plain JSON Fusion 360 tool library with holder geometry on disk
    When I import the fusion-360-json-library
    Then the imported plain JSON tool library preserves cutter dimensions, cutting presets, and holder geometry

  Scenario Outline: Unpacking an invalid <fault> portable .chipz archive is rejected
    Given an invalid <fault> portable bundle on disk
    When I attempt to unpack the portable bundle
    Then unpacking reports a <fault> bundle rejection

    Examples:
      | fault                   |
      | chipz-oversized-archive |
      | chipz-missing-manifest  |
      | chipz-checksum-mismatch |

  Scenario Outline: Packing a project with a <fault> fault into a portable bundle is rejected
    Given a project on disk with the <fault> packing fault
    When I attempt to pack the project into a portable bundle
    Then packing reports a <fault> bundle rejection

    Examples:
      | fault                |
      | chipz-external-asset |
      | chipz-missing-model  |

  Scenario: Packing and unpacking a project referencing an external asset succeeds with explicit permission
    Given a project on disk with the chipz-external-asset packing fault
    When I pack and unpack the external-asset project with explicit external-asset permission
    Then the unpacked external-asset project preserves its project name and model count
