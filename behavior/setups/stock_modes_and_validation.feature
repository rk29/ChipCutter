@setups @stock
Feature: Setup Stock Modes and Validation
  As a CNC Machinist
  I want relative box, fixed box, and cylindrical stock modes to compute exact setup bounds and invalid stock or carryover configurations to fail validation
  So that machining operations always reference physically valid raw stock

  Scenario Outline: Configuring a setup stock mode computes exact resolved stock bounds
    Given a 3D part model in default-stock with generated dimensions
    When I resolve the setup with <stock_mode> stock mode
    Then the resolved <stock_mode> stock bounds match the generated parameters

    Examples:
      | stock_mode        |
      | relative-box      |
      | fixed-box         |
      | relative-cylinder |
      | fixed-cylinder    |

  Scenario Outline: Configuring invalid fixed stock fails project validation with a specific stock error
    Given a 3D part model in default-stock with generated dimensions
    When I configure fixed stock <fault>
    And I validate the project
    Then project validation reports a <reason> stock error

    Examples:
      | fault                  | reason                    |
      | smaller-than-part      | stock-smaller-than-part   |
      | non-positive-dimension | non-positive-stock-bounds |

  Scenario Outline: Configuring an invalid stock carryover setup reference fails project validation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3-axis setup with rectangular-box stock
    When I configure stock carryover to reference <ref_kind> setup
    And I validate the project
    Then project validation reports a <reason> stock error

    Examples:
      | ref_kind | reason                |
      | same     | same-setup-carryover  |
      | later    | later-setup-carryover |
