@project @workholding
Feature: Unified Sample Catalog Slugs, Machine Limit Validation, and Workholding Consistency
  As a CNC Machinist
  I want built-in sample slugs, machine travel and spindle limit checks, and workholding fixture duplication and validation rules to share one canonical implementation
  So that sample projects resolve identically everywhere, backplot and project validation report matching machine diagnostics, and duplicated setup blocks never stack on top of each other

  @ignore
  Scenario: Built-in sample catalog slugs resolve consistently across gallery and command interfaces
    Given the built-in sample project catalog is available
    When I query all canonical built-in sample slugs and legacy aliases
    Then every gallery sample resolves to a unique canonical catalog entry with zero slug drift

  @ignore
  Scenario: Machine travel and spindle overspeed violations report identical diagnostics in project validation and backplot
    Given a target machine of class compact-travel-limit
    And a 3-axis setup whose toolpath exceeds machine X travel and maximum spindle RPM
    And toolpaths have been generated and posted for the setup
    When I validate the project
    And I run standalone G-code backplot verification against the same machine profile
    Then project validation reports machine travel-limit and spindle-rpm-limit warnings
    And standalone backplot reports matching machine travel-limit and spindle-rpm-limit warnings

  @ignore
  Scenario: Duplicating a 1-2-3 setup block offsets the duplicate clear of the original
    Given a 3-axis setup with riser-block-box stock
    And setup-blocks-1-2-3 mounted on the setup
    When I duplicate the 1-2-3 setup block fixture
    Then the setup contains 2 setup-blocks-1-2-3 fixtures
    And the duplicated 1-2-3 setup block is offset along X clear of the original block by at least 10 mm

  @ignore
  Scenario: An out-of-range fixture-plate clamp overhang is rejected consistently by project validation
    Given a 3-axis setup with a modular fixture plate
    When I add a fixture-plate clamp with an out-of-range nose overhang
    And I validate the project
    Then project validation reports a fixture-clamp-overhang-out-of-range setup error
