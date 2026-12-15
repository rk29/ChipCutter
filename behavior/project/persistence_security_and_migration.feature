@project @persistence @bundle
Feature: Legacy Project Migration, Plain JSON Tool Library Import, and Portable Bundle Security
  As a CNC Machinist
  I want authentic legacy project files to upgrade losslessly, plain JSON tool libraries with holder geometry to import cleanly, and tampered or unsafe portable project bundles to be rejected unless explicitly permitted
  So that historical shop projects and shared archives remain reliable and safe to open

  Scenario: Opening authentic legacy project versions upgrades them losslessly and importing a plain JSON tool library preserves holder geometry
    Given authentic legacy project files across prior project format versions and a plain JSON tool library with holder geometry
    When I open the legacy project file
    And I import the fusion-360-json-library
    Then every authentic legacy project version upgrades losslessly with all setups, operations, and tools intact
    And the imported plain JSON tool library preserves cutter dimensions, cutting presets, and holder geometry

  Scenario: Rejecting an oversized portable .chipz archive when unpacking
    Given an invalid chipz-oversized-archive portable bundle on disk
    When I attempt to unpack the portable bundle
    Then unpacking rejects the chipz-oversized-archive bundle with a clear error

  Scenario: Rejecting a portable .chipz archive missing its project manifest when unpacking
    Given an invalid chipz-missing-manifest portable bundle on disk
    When I attempt to unpack the portable bundle
    Then unpacking rejects the chipz-missing-manifest bundle with a clear error

  Scenario: Rejecting a portable .chipz archive with a tampered model checksum when unpacking
    Given an invalid chipz-checksum-mismatch portable bundle on disk
    When I attempt to unpack the portable bundle
    Then unpacking rejects the chipz-checksum-mismatch bundle with a clear error

  Scenario: Rejecting a project referencing an external asset when packing without permission, and allowing explicit opt-in
    Given a project on disk with the chipz-external-asset packing fault
    When I attempt to pack the project into a portable bundle
    And I pack and unpack the external-asset project with explicit external-asset permission
    Then packing rejects the chipz-external-asset project with a clear error
    And packing and unpacking with explicit external-asset permission loads the referenced project cleanly

  Scenario: Rejecting a project referencing missing model bytes when packing into a portable bundle
    Given a project on disk with the chipz-missing-model packing fault
    When I attempt to pack the project into a portable bundle
    Then packing rejects the chipz-missing-model project with a clear error
