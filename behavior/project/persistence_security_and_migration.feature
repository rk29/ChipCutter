@project @persistence @bundle
Feature: Legacy Project Migration, Plain JSON Tool Library Import, and Portable Bundle Security
  As a CNC Machinist
  I want authentic legacy project files to upgrade losslessly, plain JSON tool libraries with holder geometry to import cleanly, and tampered or unsafe portable project bundles to be rejected unless explicitly permitted
  So that historical shop projects and shared archives remain reliable and safe to open

  @ignore
  Scenario: Opening authentic legacy project versions upgrades them losslessly and importing a plain JSON tool library preserves holder geometry
    Given authentic legacy project files across prior project format versions and a plain JSON tool library with holder geometry
    When I open the legacy project file
    And I import the fusion-360-json-library
    Then every authentic legacy project version upgrades losslessly with all setups, operations, and tools intact
    And the imported plain JSON tool library preserves cutter dimensions, cutting presets, and holder geometry

  @ignore
  Scenario: Rejecting oversized, external-asset, missing-manifest, missing-model, and checksum-mismatched portable project bundles while allowing explicit external-asset opt-in
    Given chipz-security-matrix on disk
    When I attempt to unpack the invalid chipz-bundles
    And I unpack the external-asset portable bundle with explicit external-asset permission
    Then attempting to unpack rejects the chipz-oversized-archive with a clear error
    And attempting to unpack rejects the chipz-external-asset with a clear error
    And attempting to unpack rejects the chipz-missing-manifest with a clear error
    And attempting to unpack rejects the chipz-missing-model with a clear error
    And attempting to unpack rejects the chipz-checksum-mismatch with a clear error
    And unpacking with explicit external-asset permission loads the referenced project cleanly
